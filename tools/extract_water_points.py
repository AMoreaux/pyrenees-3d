#!/usr/bin/env python3
"""OpenStreetMap water points for US-29 (Hydratation).

Builds `crates/pyren3d-viewer/assets/water-points.geojson` from the raw OSM
`/api/0.6/map` downloads of the terrain bbox (the same 16 files the US-19
trails, the US-21 areas and the US-27 places were built from), and the
US-20 refuges extract (`refuges.geojson`, matched by OSM id).

Kept (page US-29, « Points d'eau »):

* `natural=spring` — nodes, and ways / relations at the mean of their
  nodes (« source »);
* `amenity=drinking_water` — nodes, ways and relations the same way
  (« point d'eau potable »);
* the refuges of the US-20 extract whose OSM element carries
  `drinking_water=yes` (« refuge ») — matched by the `id` of the extract
  (`node/…`, `way/…`, `relation/…`), placed where the extract places the
  refuge.

Potability:

* `amenity=drinking_water`, or `drinking_water=yes`: potable;
* `drinking_water=no`: EXCLUDED (OSM says the water must not be drunk: it
  would be no help to show it as a water point, and « Remplir » there would
  contradict the tag);
* any other spring (no tag, or `drinking_water` with another value such as
  `conditional` or `treated`): kept, « potabilité non garantie ».

A point that is both a spring and a tap (same element) counts once, as a
tap (potable). Properties: `id` (`node/123`…), `kind` (`source`,
`robinet` or `refuge`), `potable` (bool), `name` when tagged, `refuge_id`
for refuges. Coordinates are rounded to 5 decimals (about 1 m). Points
outside the bbox are dropped.

Usage (from the repository root):
    python3 tools/extract_water_points.py OSM_DIR REFUGES_GEOJSON OUTPUT_GEOJSON

e.g.
    python3 tools/extract_water_points.py osmmap/ \
        crates/pyren3d-viewer/assets/refuges.geojson \
        crates/pyren3d-viewer/assets/water-points.geojson
"""

import glob
import json
import os
import sys
import xml.etree.ElementTree as ET
from collections import Counter

BBOX = (0.50, 42.57, 0.73, 42.71)


def inside(p):
    return BBOX[0] <= p[0] <= BBOX[2] and BBOX[1] <= p[1] <= BBOX[3]


def classify(tags):
    """`(kind, potable)` of an OSM element, or None when it is no water point."""
    dw = tags.get("drinking_water")
    if dw == "no":
        return None
    if tags.get("amenity") == "drinking_water":
        return ("robinet", True)
    if tags.get("natural") == "spring":
        return ("source", dw == "yes")
    return None


def main():
    if len(sys.argv) != 4:
        print(__doc__)
        sys.exit(2)
    osm_dir, refuges_path, out_path = sys.argv[1:]
    nodes, tagged = {}, {}
    ways, rels = {}, {}
    for path in sorted(glob.glob(os.path.join(osm_dir, "*.osm"))):
        root = ET.parse(path).getroot()
        for el in root:
            tags = {t.get("k"): t.get("v") for t in el.findall("tag")}
            if el.tag == "node":
                nid = int(el.get("id"))
                nodes[nid] = (float(el.get("lon")), float(el.get("lat")))
                if tags:
                    tagged[("node", nid)] = tags
            elif el.tag == "way":
                wid = int(el.get("id"))
                ways[wid] = [int(n.get("ref")) for n in el.findall("nd")]
                if tags:
                    tagged[("way", wid)] = tags
            elif el.tag == "relation":
                rid = int(el.get("id"))
                rels[rid] = [(m.get("type"), int(m.get("ref"))) for m in el.findall("member")]
                if tags:
                    tagged[("relation", rid)] = tags

    def way_points(wid):
        return [nodes[n] for n in ways.get(wid, []) if n in nodes]

    def position(osm_type, osm_id):
        if osm_type == "node":
            return nodes.get(osm_id)
        if osm_type == "way":
            pts = way_points(osm_id)
            # A closed way repeats its first node.
            if len(pts) >= 2 and pts[0] == pts[-1]:
                pts = pts[:-1]
        else:
            pts = [p for t, ref in rels.get(osm_id, []) if t == "way" for p in way_points(ref)]
            pts += [nodes[ref] for t, ref in rels.get(osm_id, []) if t == "node" and ref in nodes]
        if not pts:
            return None
        return (sum(p[0] for p in pts) / len(pts), sum(p[1] for p in pts) / len(pts))

    features = []
    stats = Counter()

    def add(osm_type, osm_id, kind, potable, name, point, refuge_id=None):
        props = {"id": f"{osm_type}/{osm_id}", "kind": kind, "potable": potable}
        if name:
            props["name"] = name
        if refuge_id:
            props["refuge_id"] = refuge_id
        geometry = {"type": "Point", "coordinates": [round(point[0], 5), round(point[1], 5)]}
        features.append({"type": "Feature", "properties": props, "geometry": geometry})
        stats[kind] += 1
        if not potable:
            stats["non_garantie"] += 1

    excluded = 0
    for (osm_type, osm_id), tags in sorted(tagged.items(), key=lambda kv: (kv[0][0], kv[0][1])):
        if tags.get("natural") == "spring" or tags.get("amenity") == "drinking_water":
            if tags.get("drinking_water") == "no":
                excluded += 1
                continue
        c = classify(tags)
        if c is None:
            continue
        p = position(osm_type, osm_id)
        if p is None or not inside(p):
            continue
        name = (tags.get("name") or "").strip()
        add(osm_type, osm_id, c[0], c[1], name, p)

    # Refuges of the US-20 extract with drinking_water=yes on their element.
    with open(refuges_path, encoding="utf-8") as fh:
        refuges = json.load(fh)
    for f in refuges.get("features", []):
        rid = (f.get("properties") or {}).get("id") or ""
        osm_type, _, num = rid.partition("/")
        if osm_type not in ("node", "way", "relation") or not num.isdigit():
            continue
        tags = tagged.get((osm_type, int(num)), {})
        if tags.get("drinking_water") != "yes":
            continue
        lon, lat = f["geometry"]["coordinates"][:2]
        if not inside((lon, lat)):
            continue
        add(osm_type, int(num), "refuge", True, f["properties"].get("name", ""), (lon, lat), rid)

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
    stats["exclues_drinking_water_no"] = excluded
    print(dict(stats), file=sys.stderr)


if __name__ == "__main__":
    main()
