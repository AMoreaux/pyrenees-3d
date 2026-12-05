# Végétation et rochers (US-21)

Procedural 3D elements near the ground: trees (pin à crochets, sapin
pectiné, hêtre, pin sylvestre, three variants each, and snags), blocks,
scree clasts and névés. They serve the views close to the terrain and fade
out in a high Carte view, so the massif is not bristled and the forest
already on the orthophoto is not drawn twice.

| Part | Where |
|---|---|
| Every number of the spec (grids, jitter, z_eff, densities, exclusions, LOD, fades, mode factors, heights, regulator, range rule, storage keys) | `crates/pyren3d-terrain/src/vegetation/spec.rs` |
| Switch, density, V key, seeded random numbers, smoothstep, z_eff | `vegetation/mod.rs` |
| Orthophoto classification | `vegetation/photo.rs` |
| Placement, exclusion corridors | `vegetation/place.rs` |
| LOD bands, dithered fades, hysteresis, mode factors, height visibility | `vegetation/lod.rs` |
| Frame-time p90, regulator, 1 500 ↔ 3 000 m range | `vegetation/regulator.rs` |
| Procedural meshes | `vegetation/mesh.rs` |
| OSM areas (water, glacier, scree, rock, forest, roads) | `crates/pyren3d-terrain/src/osm_areas.rs` |
| Frame loop: plan, generation, snapping, LOD lists, draws, info hook | `crates/pyren3d-viewer/src/app_vegetation.rs` |
| Pipeline, instance buffer | `vegetation_gpu.rs`, `vegetation.wgsl` |
| Switch, density, announcement, `window` hooks | `vegetation.rs`, `vegetation.css`, `index.html` |
| Classification hook on the composited photo | `ortho_gpu.rs` (`place`, `classify_pending`) |
| Understory tint | `shader.wgsl` (`canopy_weight`, `frame.veg`) |

Everything in `pyren3d-terrain` is pure and tested natively (`cargo test -p
pyren3d-terrain vegetation osm_areas mesh_height`).

## Placement

* Fixed 256 m tiles of the local frame (column = ⌊x / 256⌋, row = ⌊y / 256⌋,
  x east and y north from the projection centre, which never moves). Seed =
  hash(column, row, type, generator version `GENERATOR_VERSION`).
* Candidate grids: trees 3 m, blocks 6 m, clasts 1.2 m (two draws per cell:
  0.8 / m² needs more than one per 1.44 m²), névés 5 m. Each candidate moves
  by up to ±45 % of the step on each axis. It is kept when its rank `u`
  (in [0, 1[) is below `p(x)`; the stored `key = u / p` is compared with the
  density at draw time, which is exactly `u < p × density`. Lowering the
  density therefore only removes elements and never moves one; the
  elements of a tile are sorted by key, so a density is a prefix.
* Effective altitude `z_eff = z + Δ · n · smoothstep(5°, 20°, θ)` (n = +1 on
  a north-facing slope, −1 south; Δ = 120 m trees, 250 m névés, 0 blocks).
  All transitions are smoothsteps.
* Trees: dense forest fades like the Relief palette (2 100 m ± 75 m, slope
  35° ± 4°); isolated pines to z_eff 2 230 m ± 60 m (≈ 2 350 m on the south,
  ≈ 2 110 m on the north). With the photo (Photo and Mélange): `p = canopy
  cover × model envelope × 0.7`; zero on photographed grass, snow or water,
  even inside an OSM forest polygon; half the Relief rule in an undetermined
  cell (confidence < 0.6) or a shadow. Relief, or no photo yet: OSM
  forest/wood polygons (60 %), model forest elsewhere (25 %), isolated pines
  (5 %), × 0.15 on OSM scree or bare rock. Species by z_eff (beech and Scots
  pine low, fir in the middle, hook pine up to the tree line); 3 % of the
  pines above 2 100 m are snags.
* Blocks: 4 / ha background, 60 / ha in a mineral zone (photo rock or
  mineral; Relief: OSM scree / bare rock or the palette's rock weight), 120 /
  ha at the foot of a cliff (ground rising faster than tan 45–55° within
  25 m), none above 40–50° of slope.
* Scree: slope 22–42° (smooth edges), 0.8 clast / m² on sure scree, generated
  in 64 m sub-tiles within 120 m of the camera.
* Névés (decision 17): in Photo **and Mélange** only on sure snow (class snow
  ≥ 0.7 confidence, patch ≥ 50 m²); in Relief, and on any tile without photo
  (Relief fallback), from z_eff (Δ = 250 m, limit 2 800 m ± 100 m), slope
  (35–50°) and concavity (ground below the mean of its neighbours at 15 m);
  never on an OSM glacier; thickness 0.3–1.2 m; not affected by the density.
* The analysis of the terrain (altitude, slope, aspect, cliffs, hollows)
  reads only the GLO-30 base levels, which are loaded at start and never
  leave: placement does not depend on which MDT05 tiles happened to be
  loaded. The drawn height comes from the drawn mesh (see LOD).
* Generation runs on the main thread, row by row, within a shared budget of
  about 1 ms per frame (`GENERATION_BUDGET_MS`) together with the photo
  classification. **Deviation**: the spec plans a worker; the app has none.
  A 256 m tree tile costs ≈ 1.3 ms natively.
* Each type is generated only where it can show: trees out to the tree
  range, blocks to 300 m, névés to their draped range, scree to 120 m (each
  with its own seed, so the result is the same as a whole tile). Trees are
  kept on the CPU nearest first, up to twice the instance budget; farther
  tiles wait. No persistent instance cache (decision 20).

## Classification of the orthophoto

The placement reads the same photo the terrain shows. When `ortho_gpu.rs`
writes a WMTS tile into its layer (PNOA, or the PNOA + BD ORTHO composite of
US-17b), zooms 13 to 17 are queued and classified a few rows per frame into a
`PhotoGrid`: cells of about 2 m (2 × 2 px at z17), each with a class (canopy,
grass, rock, mineral, snow, water, shadow), a confidence and a canopy weight,
plus a 16 × 16 mean colour. No GPU read-back. A cell is classified on its
mean colour; separate starting thresholds for PNOA and BD ORTHO
(`PNOA_THRESHOLDS`, `BDORTHO_THRESHOLDS`; a cell takes BD ORTHO where PNOA had
no coverage before the composite). Below 0.6 the cell is undetermined and
the density there is halved. Sure-snow patches of ≥ 50 m² are flagged per
tile (a patch cut by the tile edge only counts its part: safe side).

Placement reads the finest classified zoom ≤ 17 (finer zooms are ignored so a
tile does not change as the camera comes closer). A tile placed without
photo uses the Relief rules and is placed again 600 ms after a photo (or a
finer one) arrives over it, later while the camera is within 150 m.

## Sources and priority

The ortho decides the nature (vegetation, mineral, snow, water). OSM decides
the sub-type (scree or rock, forest) and the water and glacier outlines. The
model (altitude, slope, aspect) is the fallback. In Relief: OSM, then the
model, no photo understory.

## Exclusions

Void, then a smoothstep ramp of the keep probability:

| Object | Void | Ramp |
|---|---:|---:|
| Trail (US-19), also when hidden with L | 2.0 m | 6.0 m |
| Road or track (trails extract non-path ways, `osm-areas` roads) | 5 m | 9 m |
| Refuge (US-20) | 25 m | 40 m |
| Lake (OSM outline; nothing inside) | 4 m | 10 m |
| Photo point | 6 m | 12 m |
| GPX track, while loaded | 1.5 m | 4 m |

A change of the exclusions (trails or areas loaded, a photo or a track added
or removed) or of the habillage rule (Photo/Mélange ↔ Relief) regenerates the
tiles, nearest first, the old elements staying until replaced.

## LOD, fades and visibility

| | Au sol (× 1.0) |
|---|---|
| Trees | full mesh 0–80 m (≤ 1 500 triangles), simplified 80–250 m (≤ 120), impostor to the range, off beyond |
| Snags | full 0–80 m, simplified to 250 m |
| Blocks | ≥ 2 m to 300 m, smaller to 150 m |
| Clasts | volume to 70 m, then draped (flattened) to 120 m |
| Névés | volume to 500 m, then draped to 1 500 m |

* Vol × 0.8, Carte × 0.7 on every distance. Cross-fade over 10 % of each
  threshold (at least 5 m) with complementary Bayer 4 × 4 dithers (no pixel
  drawn twice, none left empty); hysteresis ± 3 %: each instance keeps its
  band and changes it only outside both fade windows, so the change shows
  nothing.
* Near the camera elements fade between 2.0 m and 0.8 m (no collision,
  decision 16). They are invisible to picking and to « Voler jusqu'ici »
  (both read the heightmap).
* Carte and Vol: by height above ground, trees 400–1 200 m, rocks 150–500 m,
  névés 800–1 500 m (whole instances thin out, stable per instance); from
  1 500 m nothing is drawn and the terrain is untouched: identical images
  with the switch on or off.
* Elements stand on the drawn terrain: their height is the drawn mesh's
  (same triangles, `mesh_height`), re-snapped when the drawn tiles change;
  trunks go 6 % of their height into the ground, stones and slabs follow the
  slope.

## Rendering

* One instanced pipeline; per draw a 256-byte uniform (dynamic offset); all
  instance lists in one vertex buffer bound with a byte offset (WebGL2: no
  storage buffers, no base instance). One draw per model × LOD: 12 tree
  models × 2 meshes + 1 impostor draw + 2 snag + 3 block + 1 clast + 1 névé
  = **32 draw calls at most** (≤ 40). At most 45 000 instances, nearest
  tiles first.
* Lit like the terrain (sun, sky, bounce, US-18 haze), no hillshade. Elements
  **receive** the US-18 cast shadows (trees within 150 m, blocks within 60 m,
  × 0.5 at regulator step 1). **Deviation**: they do not cast into the
  US-18 shadow map. That map covers every drawn tile (10 m and more per
  texel) and is only redrawn when the sun or the tiles change; a tree would
  be about one texel and would force a redraw on every move.
* **Deviation**: the impostor is one camera-facing quad per tree with an
  analytic silhouette per species and a rounded, lit normal, not an 8-view
  lit billboard atlas (no texture baking at run time).
* Crowns sway slightly, off with `prefers-reduced-motion`.
* Photo and Mélange: an element's tint is 60 % the photo under it (16 m mean)
  and 40 % its base colour. Under the 3D trees the photographed canopy is
  darkened × 0.55 and desaturated × 0.6, weighted by the trees' opacity
  (height visibility × density), out to the drawn tree range, and nothing
  beyond it (`frame.veg`, `canopy_weight` with the PNOA thresholds). Relief:
  base colours, no photo understory.

## Regulator and tree range

* Regulator (decision 18), on the p90 of the frame times of the last 2 s:
  above 18.5 ms it steps down, one step per fresh 2 s window: 1 shorter
  element shadows (× 0.5), 2 LOD × 0.75, 3 density × 0.7, 4 impostors capped
  at 750 m, 5 no full mesh. At step 5, still slow: elements kept to 400 m and
  nothing more (≈ 45 fps accepted). It never switches the layer off; the
  panel shows « Simplifié automatiquement pour garder la fluidité ». Not in
  the spec: after 15 s under 14 ms it climbs back one step, so a one-off
  stall does not degrade for good. Frames over 1 s (hidden tab) are ignored.
  Written for any layer; US-18 keeps its own shadow guard.
* Tree range (decision 19): 1 500 m; 3 000 m after 15 s on foot at step 0
  with the p90 under 14 ms for 15 s; back to 1 500 m as soon as the regulator
  leaves step 0 or the p90 exceeds 16.7 ms for 2 s; after a fall, 20 s under
  the rise conditions before a new rise. Vol × 0.8, Carte × 0.7.

## Switch, keys, storage

* « Végétation et rochers » (« Arbres, blocs, éboulis, névés ») in the
  « Habillage » panel under Photo / Mélange / Relief, with Densité Léger
  (35 %) / Moyen (65 %) / Complet (100 %, default). On by default. Stored in
  `localStorage`: `pyrenees3d.vegetation` (`1` / `0`) and
  `pyrenees3d.vegetation.densite` (`leger`, `moyen`, `complet`). No account.
* **V** (`KeyboardEvent.code` `KeyV`, the same key on AZERTY and QWERTY), in
  every camera mode; ignored with Ctrl, Alt or Meta (Ctrl+V pastes) and in a
  text field. Listed in « Commandes » (?). The panel is desktop only; when
  it is not on screen, V shows a 2 s announcement where it would be. No key
  for the density.
* Off: drawing stops at once; the GPU buffers and the generated elements are
  freed after 20 s. The photo classification stays (CPU, a few MB) so a
  return is immediate.
* The OSM credit (`#credit-osm`) shows while the layer is on, as for the
  trails.

## Debug hooks

* `window.pyren3dVegetationInfo()` → JSON: `enabled`, `density`, `habillage`,
  `rule`, `mode`, `heightAboveGroundM`, `visible`, `instances` (trees full /
  simplified / impostor, snags, blocks, clasts, neves, total, stored),
  `drawCalls`, `triangles`, `tiles` (generated, byKind, pending,
  regenerating, resnapPending), `treeRangeM`, `treeRangeExtended`,
  `distances`, `regulator` (step, p90Ms, floor400, message), `understory`,
  `photoGrids`, `classifyBacklog`, `osmAreas`, `gpuBytes`, `cpuMsAvg`.
* `window.pyren3dSetVegetation(on, densite?)`: `on` true / false (or
  `null` to keep it), `densite` `leger` / `moyen` / `complet`. Returns
  false on a bad argument.

## OSM areas (decision 29)

`crates/pyren3d-viewer/assets/osm-areas.geojson` (≈ 820 KB, 180 KB gzipped):
1 215 features — 318 water (`natural=water`, incl. lakes, reservoirs,
ponds, lagoons), 19 glaciers, 147 scree, 46 bare rock, 55 `landuse=forest`,
13 `natural=wood` polygons (multipolygon relations assembled, holes kept),
and 617 road and track centre lines (`highway=*` other than the path-like
values, minus the ways already in `trails.geojson`). Header as
`trails.geojson`: `source`, `license: ODbL-1.0`, `attribution: © les
contributeurs OpenStreetMap`, `bbox`.

It is fetched at run time with the US-19 trails, in the same batch
(`trails::load`), under the same credit, and kept in
`TrailState::areas` (`Rc<OsmAreas>`) for US-22: `in_water(x, y)`,
`in_glacier(x, y)`, `shore_distance_m(x, y, max)`, `flags_at`, `rasterize`,
`roads`.

### How to regenerate osm-areas.geojson

Input: the raw OSM `/api/0.6/map` downloads (`*.osm`) of the bbox
`0.50,42.57,0.73,42.71` — the API caps one request at 0.25 square degree and
50 000 nodes, so the bbox is fetched in tiles (the 16 files the US-19 extract
was built from), for example
`curl -o osmmap/0.50_42.57.osm "https://api.openstreetmap.org/api/0.6/map?bbox=0.50,42.57,0.5575,42.605"`
and so on over the grid, all in one directory. Then, from the repository
root (Python 3, standard library only):

```sh
python3 tools/extract_osm_areas.py osmmap/ \
    crates/pyren3d-viewer/assets/trails.geojson \
    crates/pyren3d-viewer/assets/osm-areas.geojson
```

The script assembles the multipolygon rings (a ring left open by a member way
outside the downloaded area is closed straight; every such closure lies
outside the bbox), clips to the bbox plus 0.004°, simplifies with
Douglas-Peucker in metres (lakes 1.5 m, glaciers 3 m, others 4–5 m, roads
1.5 m), drops slivers, and rounds to 5 decimals.

## Licence

OpenStreetMap data © les contributeurs OpenStreetMap, ODbL 1.0
(<https://www.openstreetmap.org/copyright>). The placement also reads the
PNOA (CC BY 4.0 scne.es) and BD ORTHO (Licence Ouverte 2.0) photos already
credited by US-17 and US-17b.
