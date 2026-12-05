#!/usr/bin/env python3
"""OpenStreetMap areas for US-21 (Végétation et rochers) and US-22.

Builds `crates/pyren3d-viewer/assets/osm-areas.geojson` from the raw OSM
`/api/0.6/map` downloads of the terrain bbox (the same 16 files the US-19
trails extract was built from):

* polygons: `natural=water` (lakes, reservoirs, ponds, lagoons...),
  `natural=glacier`, `natural=scree`, `natural=bare_rock`, `landuse=forest`
  and `natural=wood`, from closed ways and from `type=multipolygon`
  relations (outer and inner rings assembled from their member ways);
* lines: road and track centre lines (`highway=*` other than the path-like
  values already in `trails.geojson`), skipping the ways `trails.geojson`
  already carries (they are exclusions there already).

Coordinates are rounded to 5 decimals (about 1 m), rings are simplified with
Douglas-Peucker in local metres and clipped to the bbox plus a small margin.

Usage (from the repository root):
    python3 tools/extract_osm_areas.py OSM_DIR TRAILS_GEOJSON OUTPUT_GEOJSON

e.g.
    python3 tools/extract_osm_areas.py osmmap/ \
        crates/pyren3d-viewer/assets/trails.geojson \
        crates/pyren3d-viewer/assets/osm-areas.geojson

OSM_DIR holds the `/api/0.6/map` downloads (`*.osm` files) that tile
the bbox 0.50,42.57,0.73,42.71 (see docs/vegetation.md).
"""

import glob
import gzip
import json
import math
import os
import sys
import xml.etree.ElementTree as ET
from collections import Counter, defaultdict

BBOX = (0.50, 42.57, 0.73, 42.71)
# Polygons are clipped to the bbox grown by this margin (degrees).
MARGIN_DEG = 0.004
# Douglas-Peucker tolerance per kind, metres. Lakes and glaciers are kept
# tighter: their outline is an exclusion edge (4 m void around a lake).
TOLERANCE_M = {
    "water": 1.5,
    "glacier": 3.0,
    "scree": 4.0,
    "bare_rock": 4.0,
    "forest": 5.0,
    "wood": 5.0,
}
ROAD_TOLERANCE_M = 1.5
# Rings smaller than this (m²) are dropped (tiny ponds and slivers stay
# when they are lakes: water keeps everything above 20 m²).
MIN_AREA_M2 = {"water": 20.0}
DEFAULT_MIN_AREA_M2 = 200.0
# `highway` values of trails: the US-19 extract holds them; not roads.
PATH_LIKE = {"path", "footway", "steps", "via_ferrata", "bridleway", "cycleway"}
# Not a physical road (or not one yet).
NOT_ROADS = {"proposed", "construction", "abandoned", "razed", "platform", "corridor",
             "services", "rest_area", "elevator", "bus_stop"}

LAT0 = 0.5 * (BBOX[1] + BBOX[3])
M_PER_DEG_LAT = 111_320.0
M_PER_DEG_LON = 111_320.0 * math.cos(math.radians(LAT0))


def kind_of(tags):
    natural = tags.get("natural")
    if natural in ("water", "glacier", "scree", "bare_rock", "wood"):
        return natural
    if tags.get("landuse") == "forest":
        return "forest"
    return None


def to_m(p):
    return ((p[0] - BBOX[0]) * M_PER_DEG_LON, (p[1] - BBOX[1]) * M_PER_DEG_LAT)


def ring_area_m2(ring):
    pts = [to_m(p) for p in ring]
    s = 0.0
    for i in range(len(pts) - 1):
        s += pts[i][0] * pts[i + 1][1] - pts[i + 1][0] * pts[i][1]
    return 0.5 * s


def dp(points, tol):
    """Douglas-Peucker on lon/lat points, tolerance in metres."""
    if len(points) < 3:
        return points
    keep = [False] * len(points)
    keep[0] = keep[-1] = True
    stack = [(0, len(points) - 1)]
    pm = [to_m(p) for p in points]
    while stack:
        a, b = stack.pop()
        ax, ay = pm[a]
        bx, by = pm[b]
        dx, dy = bx - ax, by - ay
        length = math.hypot(dx, dy)
        best, index = -1.0, -1
        for i in range(a + 1, b):
            px, py = pm[i]
            if length < 1e-9:
                d = math.hypot(px - ax, py - ay)
            else:
                d = abs(dy * (px - ax) - dx * (py - ay)) / length
            if d > best:
                best, index = d, i
        if index >= 0 and best > tol:
            keep[index] = True
            stack.append((a, index))
            stack.append((index, b))
    return [p for p, k in zip(points, keep) if k]


def simplify_ring(ring, tol):
    # Split the closed ring in two halves so DP keeps its shape.
    if len(ring) < 5:
        return ring
    half = len(ring) // 2
    first = dp(ring[: half + 1], tol)
    second = dp(ring[half:], tol)
    out = first[:-1] + second
    if out[0] != out[-1]:
        out.append(out[0])
    return out


def clip_ring(ring, box):
    """Sutherland-Hodgman against an axis-aligned box (lon/lat)."""
    x0, y0, x1, y1 = box

    def clip(points, inside, cross):
        out = []
        if not points:
            return out
        prev = points[-1]
        for cur in points:
            if inside(cur):
                if not inside(prev):
                    out.append(cross(prev, cur))
                out.append(cur)
            elif inside(prev):
                out.append(cross(prev, cur))
            prev = cur
        return out

    def at_x(x):
        return lambda p, q: (x, p[1] + (q[1] - p[1]) * (x - p[0]) / (q[0] - p[0]))

    def at_y(y):
        return lambda p, q: (p[0] + (q[0] - p[0]) * (y - p[1]) / (q[1] - p[1]), y)

    pts = ring[:-1]
    pts = clip(pts, lambda p: p[0] >= x0, at_x(x0))
    pts = clip(pts, lambda p: p[0] <= x1, at_x(x1))
    pts = clip(pts, lambda p: p[1] >= y0, at_y(y0))
    pts = clip(pts, lambda p: p[1] <= y1, at_y(y1))
    if len(pts) < 3:
        return None
    return pts + [pts[0]]


def round_ring(ring):
    out = []
    for p in ring:
        c = [round(p[0], 5), round(p[1], 5)]
        if not out or out[-1] != c:
            out.append(c)
    if out and out[0] != out[-1]:
        out.append(out[0])
    return out if len(out) >= 4 else None


def assemble(way_lists):
    """Joins member ways into rings. Returns (closed rings, forced count)."""
    pieces = [list(w) for w in way_lists if len(w) >= 2]
    rings = []
    forced = 0
    while pieces:
        ring = pieces.pop(0)
        changed = True
        while ring[0] != ring[-1] and changed:
            changed = False
            for i, piece in enumerate(pieces):
                if piece[0] == ring[-1]:
                    ring += piece[1:]
                elif piece[-1] == ring[-1]:
                    ring += piece[::-1][1:]
                elif piece[-1] == ring[0]:
                    ring = piece[:-1] + ring
                elif piece[0] == ring[0]:
                    ring = piece[::-1][:-1] + ring
                else:
                    continue
                pieces.pop(i)
                changed = True
                break
        if ring[0] != ring[-1]:
            # A member outside the downloaded area: close it straight. The
            # gap lies outside the bbox (the map call returns every way that
            # touches it), so the clip below removes the artefact.
            forced += 1
            ring.append(ring[0])
        if len(ring) >= 4:
            rings.append(ring)
    return rings, forced


def point_in_ring(p, ring):
    x, y = p
    inside = False
    for i in range(len(ring) - 1):
        (x0, y0), (x1, y1) = ring[i], ring[i + 1]
        if (y0 > y) != (y1 > y):
            if x < x0 + (y - y0) * (x1 - x0) / (y1 - y0):
                inside = not inside
    return inside


def main():
    if len(sys.argv) != 4:
        print(__doc__)
        sys.exit(2)
    osm_dir, trails_path, out_path = sys.argv[1:]
    nodes, ways, rels = {}, {}, {}
    for path in sorted(glob.glob(os.path.join(osm_dir, "*.osm"))):
        root = ET.parse(path).getroot()
        for el in root:
            if el.tag == "node":
                nodes[int(el.get("id"))] = (float(el.get("lon")), float(el.get("lat")))
            elif el.tag in ("way", "relation"):
                tags = {t.get("k"): t.get("v") for t in el.findall("tag")}
                if el.tag == "way":
                    ways[int(el.get("id"))] = (tags, [int(n.get("ref")) for n in el.findall("nd")])
                else:
                    rels[int(el.get("id"))] = (
                        tags,
                        [(m.get("type"), int(m.get("ref")), m.get("role")) for m in el.findall("member")],
                    )
    with open(trails_path, encoding="utf-8") as fh:
        trail_ids = {f["properties"]["osm_id"] for f in json.load(fh)["features"]}

    box = (BBOX[0] - MARGIN_DEG, BBOX[1] - MARGIN_DEG, BBOX[2] + MARGIN_DEG, BBOX[3] + MARGIN_DEG)
    stats = Counter()

    def way_points(wid):
        tags_nds = ways.get(wid)
        if tags_nds is None:
            return None
        pts = [nodes[n] for n in tags_nds[1] if n in nodes]
        return pts if len(pts) >= 2 else None

    def polygon_feature(osm_type, osm_id, kind, tags, outers, inners):
        tol = TOLERANCE_M[kind]
        min_area = MIN_AREA_M2.get(kind, DEFAULT_MIN_AREA_M2)

        def prepare(ring):
            ring = clip_ring(ring, box)
            if ring is None:
                return None
            ring = simplify_ring(ring, tol)
            ring = round_ring(ring)
            if ring is None or abs(ring_area_m2(ring)) < min_area:
                return None
            return ring

        polys = []
        for outer in outers:
            ring = prepare(outer)
            if ring is None:
                continue
            if ring_area_m2(ring) < 0:  # GeoJSON: outer counter-clockwise
                ring.reverse()
            polys.append([ring])
        if not polys:
            return None
        for inner in inners:
            ring = prepare(inner)
            if ring is None:
                continue
            if ring_area_m2(ring) > 0:  # holes clockwise
                ring.reverse()
            for poly in polys:
                if point_in_ring(ring[0], poly[0]):
                    poly.append(ring)
                    break
        props = {"osm_id": osm_id, "osm_type": osm_type, "kind": kind}
        if kind == "water" and tags.get("water"):
            props["water"] = tags["water"]
        if tags.get("name"):
            props["name"] = tags["name"]
        if len(polys) == 1:
            geometry = {"type": "Polygon", "coordinates": polys[0]}
        else:
            geometry = {"type": "MultiPolygon", "coordinates": polys}
        stats[kind] += 1
        return {"type": "Feature", "properties": props, "geometry": geometry}

    features = []
    # Multipolygon relations.
    for rid, (tags, members) in sorted(rels.items()):
        if tags.get("type") != "multipolygon":
            continue
        kind = kind_of(tags)
        if kind is None:
            continue
        outer_ways, inner_ways = [], []
        missing = 0
        for (mtype, ref, role) in members:
            if mtype != "way":
                continue
            pts = way_points(ref)
            if pts is None:
                missing += 1
                continue
            (inner_ways if role == "inner" else outer_ways).append(pts)
        stats["relation_missing_ways"] += missing
        outers, forced_o = assemble(outer_ways)
        inners, forced_i = assemble(inner_ways)
        stats["relation_forced_close"] += forced_o + forced_i
        feature = polygon_feature("relation", rid, kind, tags, outers, inners)
        if feature:
            features.append(feature)
    # Closed ways.
    roads = []
    for wid, (tags, nds) in sorted(ways.items()):
        kind = kind_of(tags)
        if kind is not None:
            pts = way_points(wid)
            if pts is None or len(nds) < 4 or nds[0] != nds[-1]:
                stats["open_area_way"] += 1
                continue
            feature = polygon_feature("way", wid, kind, tags, [pts], [])
            if feature:
                features.append(feature)
            continue
        highway = tags.get("highway")
        if not highway or highway in PATH_LIKE or highway in NOT_ROADS or wid in trail_ids:
            continue
        pts = way_points(wid)
        if pts is None:
            continue
        if not any(box[0] <= p[0] <= box[2] and box[1] <= p[1] <= box[3] for p in pts):
            continue
        coords = []
        for p in dp(pts, ROAD_TOLERANCE_M):
            c = [round(p[0], 5), round(p[1], 5)]
            if not coords or coords[-1] != c:
                coords.append(c)
        if len(coords) < 2:
            continue
        stats["road:" + highway] += 1
        roads.append({
            "type": "Feature",
            "properties": {"osm_id": wid, "osm_type": "way", "kind": "road", "highway": highway},
            "geometry": {"type": "LineString", "coordinates": coords},
        })
    features.sort(key=lambda f: (f["properties"]["kind"], f["properties"]["osm_id"]))
    features += roads
    out = {
        "type": "FeatureCollection",
        "source": "OpenStreetMap",
        "license": "ODbL-1.0",
        "attribution": "© les contributeurs OpenStreetMap",
        "bbox": list(BBOX),
        "features": features,
    }
    text = json.dumps(out, ensure_ascii=False, separators=(",", ":"))
    with open(out_path, "w", encoding="utf-8") as fh:
        fh.write(text)
    size = len(text.encode())
    print(dict(sorted(stats.items())))
    print("features", len(features), "bytes", size, "gzip", len(gzip.compress(text.encode(), 9)))


if __name__ == "__main__":
    main()
