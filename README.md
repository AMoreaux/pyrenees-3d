# Pyrénées 3D

A browser view of the Pyrenees. This repository is the Maladeta massif MVP: a native tool that turns one Copernicus DEM tile into a static heightmap quadtree, and a WebGL2 viewer that renders it.

The viewer keeps the canvas, the flight controls, ground walking, summit labels, the summit card, desktop search, and the Copernicus credit.

## Layout

| Crate | Role |
| --- | --- |
| `pyren3d-terrain` | Projection, quadtree, encoding, LOD, mesh. Shared by the CLI and the viewer. |
| `pyren3d-dem` | CLI. Reads a GLO-30 GeoTIFF and writes the quadtree. |
| `pyren3d-viewer` | Trunk + wasm-bindgen app. wgpu on WebGL2. |

Rust 1.87 or newer. `rust-toolchain.toml` selects stable and the `wasm32-unknown-unknown` target.

## Heightmap format

Tiles are raw little-endian `u16` decimetres (`round(metres × 10)`), absolute rather than normalised per tile. `65535` is nodata. The range covers 0 m to 6553.4 m, which is the whole of the Pyrenees and leaves the sentinel free.

A 16-bit PNG would need an image decoder in the wasm viewer and would not be bit-exact without extra care. `f32` metres would double the download for precision the 30 m DEM does not have: a decimetre is finer than GLO-30's vertical accuracy, and an integer metre such as 3404 m round-trips exactly.

Each tile stores `segments + 1` samples on a side (65 by default). Neighbouring tiles of the same level therefore share their edge posts after quantisation. The viewer builds a vertical skirt from that edge at mesh time, so a coarser neighbour does not show a gap. File row 0 is the northern edge. Tile `x` increases east and tile `y` increases north.

`index.json` records the format name and version, the WGS 84 bounds, the local projection, the root size, the level count, the sample count, the elevation range, the nodata value, and the URL pattern `{level}/{x}/{y}.u16`.

## Projection

The quadtree is a square in a local equirectangular frame centred on the bounding box. Scale is the WGS 84 meridional radius and the parallel radius at that centre. X is east and Y is north, in metres. The viewer uses the same X, stores height in Y, and stores north in Z.

Web Mercator stretches this latitude, and a UTM library is more than the 20 km box needs. Across the Maladeta bounds the parallel radius changes by about 0.2 percent, below one GLO-30 posting.

Heights are orthometric metres on the DEM vertical datum (EGM2008 for WorldDEM-30), not ellipsoidal heights. The source GeoTIFF is pixel-is-area: the tiepoint is the north-west corner of the north-west pixel. The CLI samples it with bilinear interpolation. The root square is centred on the requested box and sized to the longer side, so the box is covered and the tree stays square. For the default Maladeta box that square still lies inside the single 1° source tile.

## Generate the Maladeta tiles

The default box is longitude 0.50°E to 0.73°E, latitude 42.57°N to 42.71°N. Output goes to `data/tiles/maladeta`, which is gitignored. Regenerate it locally; do not commit it.

The source is the public Cloud Optimized GeoTIFF `Copernicus_DSM_COG_10_N42_00_E000_00_DEM`. Passing `--input` reads a file you already have. Omitting it downloads the tile into `data/cache` (also gitignored) from the AWS open-data bucket.

```sh
cargo run -p pyren3d-dem --release -- tile \
  --input /path/to/Copernicus_DSM_COG_10_N42_00_E000_00_DEM.tif
```

```sh
cargo run -p pyren3d-dem --release -- tile
```

Leaf level is chosen so the posting is at most `--target-spacing-m` (default 30 m). `--segments` defaults to 64. `--max-level` overrides the automatic depth.

The CLI prints a sample near Pico de Aneto. GLO-30 posts about 30 m, so the 3404 m summit is rounded off; a reading a little above 3360 m on that posting is expected.

## Run the viewer

Install [Trunk 0.22](https://trunkrs.dev/) (the CI workflow uses 0.22.2) and put it on `PATH`. From the viewer crate:

```sh
cd crates/pyren3d-viewer
trunk serve
```

Open the URL Trunk prints. A `post_build` hook copies `data/tiles/maladeta` to `dist/tiles` when that directory exists, so `trunk build` still succeeds before any tiles have been generated. Without them the page reports that `tiles/index.json` is missing.

```sh
trunk build --release
```

The viewer forces the wgpu GL backend, so the page uses WebGL2 even when the browser also exposes WebGPU. If WebGL2 cannot be created, the page shows that message instead of a black canvas. The Copernicus credit is in the page from the start:

> Produced using Copernicus WorldDEM-30 © DLR e.V. 2010-2014 and © Airbus Defence and Space GmbH 2014-2018, provided under COPERNICUS by the European Union and ESA, all rights reserved.

### Camera

The opening view is 42.712°N, 0.660°E, 4100 m, heading 185° (0 is north, 90 is east), pitch −10°, field of view 55°. It looks south from the north side of the Besurta toward the Aneto.

Keys are physical positions (`KeyboardEvent.code`), so the same keys work on AZERTY and QWERTY.

| Key | Action |
| --- | --- |
| W / S, or up / down | Fly along the view direction |
| A / D, or left / right | Strafe |
| E or Space / Q or C | Up / down |
| Shift / Alt | ×3 / ×0.25 speed |
| H | Return to the opening view |
| Left drag | Look |
| Wheel | Dolly along the view |
| G, or 1 / 2 | Toggle flight and ground, or pick Vol / Au sol |

Speed is `clamp(0.5 × height above ground, 20, 1200)` metres per second. The camera stays at least 25 m above the loaded terrain and at most 7000 m above the local origin. Which tiles are drawn depends on distance to each tile, including height above a reference elevation, so a high viewpoint stays on a coarse level. Every tile is still downloaded up front; the selection only changes the draw set.

### Ground mode

`G` toggles between flight and ground; `1` selects flight and `2` ground (physical keys, so the AZERTY `&` and `é` keys). The Vol | Au sol pill at the bottom centre does the same. On foot:

| Key | Action |
| --- | --- |
| W / S, or up / down | Walk forward / back (Z / S on AZERTY) |
| A / D, or left / right | Step sideways (Q / D on AZERTY) |
| Shift | Run, ×3 |
| Click | Capture the pointer for mouse look; Escape releases it |
| H | Back to flight at the opening view |

The eye is 1.7 m above the heightmap: the finest loaded tile under the walker, bilinear between posts. A nodata post is left out of the blend; a cell with no data falls back to the next coarser tile, then to the last ground walked on. Rising ground lifts the eye at once and falling ground lowers it over 0.15 s, so the eye is never below ground + 1.7 m. The pace is 1.4 m/s, 4.2 m/s with Shift, normalised on diagonals and scaled by frame time. Uphill it is multiplied by `clamp(1 − slope / 45°, 0.3, 1)`, and a step steeper than 50° is refused (the HUD says `Pente trop raide`). The walker stays inside the tileset box (0.50–0.73°E, 42.57–42.71°N). Pitch is limited to ±85° and the field of view is 70°.

Flight to ground drops onto the terrain under the camera over 1.5 s, pulled into the box first (the opening view at 42.712°N lands on the northern edge), with the pitch levelled. Ground to flight rises vertically to 300 m above the ground over 1.2 s, pitch −20°, field of view back to 55°. Choosing a summit in search while on foot switches to flight and flies there. On foot a click on the terrain captures the pointer instead of closing the summit card; Escape closes it. The HUD at the bottom left shows the position, the ground altitude, the slope under the feet (with ↗ / ↘ along the heading), and the pace. Camera keys do nothing while focus is in the search field or any other text field. The walking logic is `pyren3d-terrain/src/ground.rs` and is unit-tested.

Snow in the shader is decorative and on by default. It is not a glacier map.

## Deploy to Vercel

Link the GitHub repository to the Vercel project. Leave the root directory at the repository root and the framework preset on Other. There is no Node package. `vercel.json` sets `installCommand` to an empty string so the install step is skipped, `buildCommand` to `bash scripts/vercel-build.sh`, and `outputDirectory` to `crates/pyren3d-viewer/dist`. A push to the linked branch builds and deploys. The same command reproduces the build locally:

```sh
bash scripts/vercel-build.sh
```

The script installs rustup with the minimal profile and the `wasm32-unknown-unknown` target, downloads the Trunk 0.22.2 release binary (it does not `cargo install` Trunk), downloads `Copernicus_DSM_COG_10_N42_00_E000_00_DEM`, runs `pyren3d-dem tile`, then `trunk build --release`. The viewer requests `tiles/index.json` and `tiles/{level}/{x}/{y}.u16` relative to the page. Those files are copied from `data/tiles/maladeta` into `dist/tiles`, and Vercel serves that directory as the site root. Tile requests are not rewritten to a function.

Hobby builds are limited to 45 minutes. The first build on a branch compiles the CLI and the wasm viewer from scratch. After a successful build, Vercel restores `.vercel/cache`: the rustup toolchain, the Cargo registry and release artifacts, Trunk's downloaded wasm-bindgen and wasm-opt, and the GLO-30 GeoTIFF (about 41 MiB). Later builds recompile what changed and reuse that file instead of downloading it again.

Trunk content-hashes the `.js`, `.css`, and `.wasm` filenames, so those responses are cached for a year and immutable. `.wasm` is served as `application/wasm`. Each `.u16` tile is raw little-endian bytes with no registered media type, so it is served as `application/octet-stream`. Tile URLs and `tiles/index.json` do not contain a content hash. They are cached for a day and may be served stale for a week while revalidating. `index.html` keeps Vercel's default of revalidating on each request, so a new deploy's hashed wasm is picked up immediately.

The deployment at `https://pyrenees-3d.vercel.app` today is a prebuilt upload, not a Git build. It rewrites `/tiles/:level/:x/:y.u16` to a serverless function, `api/tile.js`, which reads a byte range out of `api/tiles.bin`. Neither file is in this repository. Once a Git deploy is serving `dist/tiles`, that function, `api/tiles.bin`, and the rewrite are unused. Do not add them back.

## Tests

```sh
cargo test --workspace
```

The GeoTIFF integration test runs only when `PYREN3D_DEM` points at the N42 E000 tile. CI does not download that tile.

```sh
PYREN3D_DEM=/path/to/Copernicus_DSM_COG_10_N42_00_E000_00_DEM.tif cargo test -p pyren3d-dem --lib
```

## Summits

Summit labels are drawn over this terrain. The official Spanish name comes first, with the UIAA altitude, and the local Aragonese or Catalan name underneath. The catalogue and the name overrides are in `data/ALTITUDES.md`. The marker sits on the heightfield (the highest sample within 45 m of the OSM point, plus 4 m), not at the official altitude. A ridge between the camera and that anchor ghosts a tier-A label and hides a tier-C one. Clicking a marker or its label dispatches `pyren3d-peak-selected` on `window`, updates `selectedPeak()`, and opens the summit card. The selected label turns orange (`#FF7A3D`, ink `#1A1206`) and the terrain draws an orange ring at the summit.

The card is the glass panel on the right. The title is the official Spanish name, with the local name underneath when it differs. The large figure is the UIAA altitude. The OSM `ele` sits under it. When the two altitudes differ, the row shows the gap in metres (`écart`). When they are equal, it reads `concordante avec UIAA`. Each figure names its source (the December 1995 UIAA bulletin, or the OpenStreetMap `ele` tag), and the OSM node links to openstreetmap.org. Escape (`KeyboardEvent.code`), the close button, or a click on empty terrain closes the card and leaves the camera where it is. Clicking another summit switches the card. Flight keys keep working while it is open. The empty photos slot is where a later story will attach pictures of that summit.

A glass search field at the top left (hidden on narrow viewports) matches `data/peaks.geojson` on the Spanish name and the local name, ignoring case and accents. A short list opens under the field. Choosing a match flies the camera to that summit and selects it, which opens the card. Escape clears the query, or leaves the field when it is already empty. Keys typed in the field do not fly the camera; `KeyboardEvent.code` flight keys are unchanged outside it.

## Not in this pass

Browser-stored photos, GPX draping, the heading tape and minimap of the designed HUD, and touch controls come later.
