# Pyrénées 3D

A desktop terrain viewer for the Maladeta massif (0.50–0.73° E, 42.57–42.71° N).
`pyren3d-dem` builds the heightfield and the peak catalogue. `pyren3d-viewer`
is a Trunk + wgpu application on WebGL2: the summits are labelled in three
tiers, and a ridge hides a label when the heightfield stands between the
camera and the summit.

## Build

Rust 1.85, the `wasm32-unknown-unknown` target, and [Trunk 0.21.14](https://github.com/trunk-rs/trunk/releases/tag/v0.21.14).

```text
cargo test --workspace
cd crates/pyren3d-viewer && trunk build --release
trunk serve
```

Open the page and the camera starts north of the Besurta, looking south
(42.712° N, 0.660° E, 4 100 m, heading 185°, pitch −10°, field of view 55°).
A hash of the form `#cam=lon,lat,alt,heading,pitch` replaces that opening view.

Flight keys follow the physical key (`KeyboardEvent.code`), so W is forward
on an AZERTY keyboard too. W and S (or the arrows) move forward and back,
A and D strafe, E or Space climbs, Q or C descends. Shift is three times
faster, Alt is a quarter speed. Drag looks around, the wheel dollies. The
camera stays at least 25 m above the terrain and at most 7 000 m.

## Labels

Each label shows the Spanish name and the altitude, then the local
Aragonese or Catalan name when it differs. Altitudes for the 15 catalogue
summits are the UIAA 1995 figures; the marker itself sits on the DEM, which
is lower than the official summit. See [data/ALTITUDES.md](data/ALTITUDES.md).

A label that the ridge hides is drawn as a ghost (tier A, and tier B while
hovered or selected) or dropped (tiers C and D). Clicking a label selects
that summit: the row turns accent orange, a ring is drawn on the ground,
and the page dispatches `pyren3d-peak-selected`. `selectedPeak()` returns
the same JSON (`{ id, nameEs, nameLocal, altitudeM, altitudeSource, tier }`,
or `{ "id": null }`). The peak card that will read this selection is not
part of this view.

## Data

- `data/terrain/dem.pyr` — cropped Copernicus WorldDEM-30, north-up f32 posts.
- `data/peaks.geojson` — 405 OSM peaks, 15 of them in the UIAA catalogue.
- `data/sources/overpass-natural-peak-2026-12-01.json` — the Overpass snapshot
  the catalogue was built from.

Copernicus WorldDEM-30 © DLR e.V. (2010–2014) and Airbus Defence and Space GmbH
(2014–2018). Summit names and positions © the OpenStreetMap contributors, under
the Open Database Licence. Catalogue altitudes © UIAA, zone 9 of the 1995
Pyrenean 3 000 m list.
