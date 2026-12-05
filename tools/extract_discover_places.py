#!/usr/bin/env python3
"""OpenStreetMap places for US-27 (Découverte): cols, parkings and lakes.

Builds `crates/pyren3d-viewer/assets/discover-places.geojson` from the raw
OSM `/api/0.6/map` downloads of the terrain bbox (the same 16 files the
US-19 trails and the US-21 areas were built from). The refuges (US-20) and
the summits (peaks catalogue) already have their own extracts.

* cols: nodes `natural=saddle` or `mountain_pass=yes` WITH a `name`
  (an unnamed saddle is no destination);
* parkings: `amenity=parking` nodes, and ways / relations at the mean of
  their nodes; the name when tagged (most are not);
* lakes: `natural=water` closed ways and multipolygon relations WITH a
  `name`, `water` absent or lake / reservoir / pond / lagoon / basin (no
  rivers); the outer ring(s), simplified (Douglas-Peucker, 6 m), for
  anchoring the destination on the nearest trail of the shore.

Coordinates are rounded to 5 decimals (about 1 m). Places outside the bbox
are dropped.

Usage (from the repository root):
    python3 tools/extract_discover_places.py OSM_DIR OUTPUT_GEOJSON

e.g.
    python3 tools/extract_discover_places.py osmmap/ \
        crates/pyren3d-viewer/assets/discover-places.geojson
"""

import glob
import json
import math
import os
import sys
import xml.etree.ElementTree as ET
from collections import Counter

BBOX = (0.50, 42.57, 0.73, 42.71)
LAKE_TOLERANCE_M = 6.0
LAKE_WATER = {None, "lake", "reservoir", "pond", "lagoon", "basin"}

LAT0 = 0.5 * (BBOX[1] + BBOX[3])
M_PER_DEG_LAT = 111_320.0
M_PER_DEG_LON = 111_320.0 * math.cos(math.radians(LAT0))


def to_m(p):
    return ((p[0] - BBOX[0]) * M_PER_DEG_LON, (p[1] - BBOX[1]) * M_PER_DEG_LAT)


def inside(p):
    return BBOX[0] <= p[0] <= BBOX[2] and BBOX[1] <= p[1] <= BBOX[3]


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


def simplify_ring(ring):
    if len(ring) < 5:
        return ring
    half = len(ring) // 2
    out = dp(ring[: half + 1], LAKE_TOLERANCE_M)[:-1] + dp(ring[half:], LAKE_TOLERANCE_M)
    if out[0] != out[-1]:
        out.append(out[0])
    return out


def rounded(points):
    out = []
    for p in points:
        c = [round(p[0], 5), round(p[1], 5)]
        if not out or out[-1] != c:
            out.append(c)
    return out


def assemble(way_lists):
    """Joins member ways into closed rings (open leftovers are closed)."""
    pieces = [list(w) for w in way_lists if len(w) >= 2]
    rings = []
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
            ring.append(ring[0])
        if len(ring) >= 4:
            rings.append(ring)
    return rings


def main():
    if len(sys.argv) != 3:
        print(__doc__)
        sys.exit(2)
    osm_dir, out_path = sys.argv[1:]
    nodes, node_tags, ways, rels = {}, {}, {}, {}
    for path in sorted(glob.glob(os.path.join(osm_dir, "*.osm"))):
        root = ET.parse(path).getroot()
        for el in root:
            tags = {t.get("k"): t.get("v") for t in el.findall("tag")}
            if el.tag == "node":
                nid = int(el.get("id"))
                nodes[nid] = (float(el.get("lon")), float(el.get("lat")))
                if tags:
                    node_tags[nid] = tags
            elif el.tag == "way":
                ways[int(el.get("id"))] = (tags, [int(n.get("ref")) for n in el.findall("nd")])
            elif el.tag == "relation":
                rels[int(el.get("id"))] = (
                    tags,
                    [(m.get("type"), int(m.get("ref")), m.get("role")) for m in el.findall("member")],
                )

    def way_points(wid):
        entry = ways.get(wid)
        if entry is None:
            return None
        pts = [nodes[n] for n in entry[1] if n in nodes]
        return pts if len(pts) >= 2 else None

    features = []
    stats = Counter()

    def add(kind, osm_type, osm_id, name, point, outline=None):
        props = {"kind": kind, "osm_type": osm_type, "osm_id": osm_id}
        if name:
            props["name"] = name.strip()
        props["lon"] = round(point[0], 5)
        props["lat"] = round(point[1], 5)
        if outline:
            geometry = {"type": "MultiLineString", "coordinates": outline}
        else:
            geometry = {"type": "Point", "coordinates": [props["lon"], props["lat"]]}
        features.append({"type": "Feature", "properties": props, "geometry": geometry})
        stats[kind] += 1

    # Cols (named nodes only).
    for nid, tags in sorted(node_tags.items()):
        if tags.get("natural") == "saddle" or tags.get("mountain_pass") == "yes":
            name = (tags.get("name") or "").strip()
            if name and inside(nodes[nid]):
                add("col", "node", nid, name, nodes[nid])

    # Parkings: nodes, then ways and relations at the mean of their nodes.
    for nid, tags in sorted(node_tags.items()):
        if tags.get("amenity") == "parking" and inside(nodes[nid]):
            add("parking", "node", nid, tags.get("name"), nodes[nid])
    for wid, (tags, _) in sorted(ways.items()):
        if tags.get("amenity") == "parking":
            pts = way_points(wid)
            if pts:
                c = (sum(p[0] for p in pts) / len(pts), sum(p[1] for p in pts) / len(pts))
                if inside(c):
                    add("parking", "way", wid, tags.get("name"), c)
    for rid, (tags, members) in sorted(rels.items()):
        if tags.get("amenity") == "parking":
            pts = [p for t, ref, _ in members if t == "way" for p in (way_points(ref) or [])]
            if pts:
                c = (sum(p[0] for p in pts) / len(pts), sum(p[1] for p in pts) / len(pts))
                if inside(c):
                    add("parking", "relation", rid, tags.get("name"), c)

    # Named lakes: outer rings.
    def lake(osm_type, osm_id, tags, rings):
        name = (tags.get("name") or "").strip()
        if not name or tags.get("water") not in LAKE_WATER or not rings:
            return
        rings = [rounded(simplify_ring(r)) for r in rings]
        rings = [r for r in rings if len(r) >= 4]
        if not rings:
            return
        pts = [p for r in rings for p in r[:-1]]
        c = (sum(p[0] for p in pts) / len(pts), sum(p[1] for p in pts) / len(pts))
        if not inside(c):
            return
        add("lake", osm_type, osm_id, name, c, rings)

    for wid, (tags, nds) in sorted(ways.items()):
        if tags.get("natural") == "water" and len(nds) >= 4 and nds[0] == nds[-1]:
            pts = way_points(wid)
            if pts:
                lake("way", wid, tags, [pts])
    for rid, (tags, members) in sorted(rels.items()):
        if tags.get("natural") == "water" and tags.get("type") == "multipolygon":
            outers = [way_points(ref) for t, ref, role in members if t == "way" and role in ("outer", "")]
            lake("relation", rid, tags, assemble([w for w in outers if w]))

    with open(out_path, "w", encoding="utf-8") as fh:
        json.dump(
            {
                "type": "FeatureCollection",
                "attribution": "© les contributeurs OpenStreetMap (ODbL 1.0)",
                "features": features,
            },
            fh,
            ensure_ascii=False,
            separators=(",", ":"),
        )
        fh.write("\n")
    print(dict(stats), file=sys.stderr)


if __name__ == "__main__":
    main()
