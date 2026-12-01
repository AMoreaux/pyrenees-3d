# Pyrénées 3D

A browser view of the Pyrenees. This repository is the Maladeta massif MVP: a native tool that turns one Copernicus DEM tile (and, near the camera, the IGN MDT05) into a static heightmap quadtree, and a WebGL2 viewer that renders it.

The viewer keeps the canvas, the flight controls, ground walking, summit labels, the summit card, desktop search, imported GPX tracks, personal photos, and the Copernicus credit.

## Layout

| Crate | Role |
| --- | --- |
| `pyren3d-terrain` | Projection, quadtree, encoding, LOD, mesh, and the pure logic of the viewer (labels, cards, ground mode, GPX tracks). Shared by the CLI and the viewer. |
| `pyren3d-dem` | CLI. Reads a GLO-30 GeoTIFF and writes the quadtree (`tile`), adds the MDT05 levels 5 and 6 (`detail`), lists the WCS requests that fetch MDT05 (`wcs-plan`). |
| `pyren3d-viewer` | Trunk + wasm-bindgen app. wgpu on WebGL2. |

Rust 1.87 or newer. `rust-toolchain.toml` selects stable and the `wasm32-unknown-unknown` target.

## Heightmap format

Tiles are raw little-endian `u16` decimetres (`round(metres × 10)`), absolute rather than normalised per tile. `65535` is nodata. The range covers 0 m to 6553.4 m, which is the whole of the Pyrenees and leaves the sentinel free.

A 16-bit PNG would need an image decoder in the wasm viewer and would not be bit-exact without extra care. `f32` metres would double the download for precision the 30 m DEM does not have: a decimetre is finer than GLO-30's vertical accuracy, and an integer metre such as 3404 m round-trips exactly.

Each tile stores `segments + 1` samples on a side (65 by default). Neighbouring tiles of the same level therefore share their edge posts after quantisation. The viewer builds a vertical skirt from that edge at mesh time, so a coarser neighbour does not show a gap. File row 0 is the northern edge. Tile `x` increases east and tile `y` increases north.

`index.json` records the format name and version, the WGS 84 bounds, the local projection, the root size, the level count, the sample count, the elevation range, the nodata value, and the URL pattern `{level}/{x}/{y}.u16`.

Levels 5 and 6 (US-15, MDT05) use the same tile format, 65 × 65 samples and 8 450 bytes, as separate files. Only the tiles that touch the MDT05 box exist, and `index.json` lists them in a `detail` block. See [Fine terrain](#fine-terrain-mdt05-us-15).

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

## Fine terrain: MDT05 (US-15)

Levels 5 and 6 of the quadtree (posts every 9.2 m and 4.6 m) come from the IGN / CNIG MDT05, 5 m, 1.ª cobertura PNOA-LiDAR, fetched from the public INSPIRE WCS (no CNIG account). Levels 0 to 4 stay GLO-30 and are never rewritten. Source, licence, sheets, the vertical-datum measurement and the blend are in [`docs/mdt05.md`](docs/mdt05.md).

```sh
cargo run -p pyren3d-dem --release -- tile      # levels 0 to 4, as above
scripts/fetch-mdt05.sh --tile                   # fetch the WCS strips, then add levels 5 and 6
```

`scripts/fetch-mdt05.sh` uses `curl`. The WCS refuses rasters wider or taller than 4096 px, so the box is fetched in overlapping strips (`pyren3d-dem wcs-plan` prints them as `name<TAB>url`) into `data/cache/mdt05`; without `--tile` it stops there and prints the `detail` command. With files already on disk, integer or float, one mosaic or several strips:

```sh
cargo run -p pyren3d-dem --release -- detail --mdt05 west.tif --mdt05 east.tif
```

`detail` reads `data/tiles/maladeta` (`--tiles`), joins the strips in Rust, writes `5/` and `6/` beside `0/` to `4/`, and updates `index.json`: `max_level` becomes 6 and a `detail` block records the source, coverage id, licence, MTN50 sheets 180 and 148, the vertical-datum note, the raster extent, the blend width and the tiles that exist. For the Maladeta box that is 896 + 3 584 = 4 480 tiles, 37 856 000 bytes (36.1 MiB), generated in about a second. They are gitignored with the rest of `data/`. `pyren3d-dem tile` deletes them (it rebuilds the base): run `detail` after it. Projected rasters (the UTM sheets of the Centro de Descargas) are refused with a message rather than misplaced.

**Heights.** MDT05 is orthometric on REDNAP, GLO-30 on EGM2008. Measured over the box, MDT05 minus GLO-30 has mean +0.07 m, median +0.44 m and std 9.6 m, which is the 30 m against 5 m difference of the terrain, not a stable datum offset. **No offset is applied.** Within 50 m (`--feather-m`) of the edge of the MDT05 raster the fine heights are blended toward the GLO-30 parent, so the terrain does not step where the coverage ends.

**Credit.** While levels 5 and 6 can be shown, the page adds `Obra derivada de MDT05 (1.ª cobertura PNOA-LiDAR) © Instituto Geográfico Nacional / CNIG.` under the Copernicus credit.

### « Détail du relief »

A slider at the bottom right with four steps. It sets both how close the camera must be for a tile to split and how dense the mesh is:

| Step | Deepest level | Base split distance | Fine split distance | Mesh |
| --- | --- | --- | --- | --- |
| Économe | 4 (GLO-30) | 2.8 × tile | none | every other post |
| Équilibré | 4 (GLO-30) | 4 × tile (as before) | none | every post |
| Détaillé | 5 (9.2 m) | 4 × tile | 2 × tile | every post |
| Maximal | 6 (4.6 m) | 4 × tile | 2.5 × tile | every post |

- The choice is kept in `localStorage` (`pyren3d.reliefDetail`) and survives a reload.
- With nothing stored, the default follows a probe of the WebGL renderer string: software rendering (SwiftShader, llvmpipe) starts on Économe; Intel, phone GPUs and unknown renderers on Équilibré; NVIDIA GeForce / RTX, AMD Radeon RX / Pro and Apple silicon on Détaillé. No default is Maximal.
- An automatic step is not stored and is lowered one step each time frames average over 45 ms for 3 s. A step the user chose is never lowered; the widget says `Images lentes : baissez le détail.`
- Levels 5 and 6 are fetched tile by tile only near the camera (at most 10 requests at a time), kept up to 420 tiles, and dropped when the slider goes below them. A fine tile is drawn only when its four siblings are loaded, and a missing or failed tile leaves its GLO-30 parent in place, so lowering the slider or a slow network never opens a hole. A tileset without a `detail` block shows `Pas de MNT 5 m dans ces tuiles` and the two upper steps behave like Équilibré.

Dev hooks, for screenshots: `window.pyren3dSetReliefDetail(level)` (0 to 3, remembered like a click), `window.pyren3dReliefDetail()` (the current step) and `window.pyren3dReliefInfo()` (JSON: step, deepest level, mesh stride, fine tiles loaded / drawn / wanted / pending / failed, renderer string, GPU class). In a software-rendered browser the default is Économe: call `pyren3dSetReliefDetail(3)` to see level 6.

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
| T | Open or close the Traces · Photos panel |
| Left / right (photo open) | Previous / next photo instead of strafing |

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

### Putting levels 5 and 6 on the site

`scripts/vercel-build.sh` does not do this today, and cannot be used as it stands to publish them. Two things in it matter:

- it runs `pyren3d-dem tile`, which deletes `data/tiles/maladeta/5` and `6` and writes an `index.json` with `max_level` 4. Levels generated earlier are gone before the copy to `dist/tiles`;
- `verify_dist` counts every `.u16` under `dist/tiles` and requires exactly `1 + 4 + … + 4^max_level` tiles. With levels 5 and 6 present only where MDT05 exists (4 480 tiles, not 5 120), it would fail the build.

It also downloads nothing from the IGN. Until a separate change teaches it to fetch MDT05, run `detail` after `tile` and build the site by hand on the machine that does the prebuilt upload:

```sh
cargo run -p pyren3d-dem --release -- tile      # levels 0 to 4
scripts/fetch-mdt05.sh --tile                   # + levels 5 and 6, about 38 MB
(cd crates/pyren3d-viewer && trunk build --release)
```

The Trunk `post_build` hook copies the whole `data/tiles/maladeta` to `crates/pyren3d-viewer/dist/tiles`, levels 5 and 6 included (`dist` is about 62 MB). Upload `dist` as before; that is under the 100 MB limit of a Hobby upload. Do not run `bash scripts/vercel-build.sh` between the two steps: it would remove them again. Do not put these tiles in `tiles.bin`: they are served as static files. Vercel checks static files before applying rewrites, so they should win over the `/tiles/:level/:x/:y.u16` rewrite of the current prebuilt deployment (confirm on the first deploy). If a fine tile is missing, the viewer keeps the GLO-30 tile in its place.

The follow-up for a Git build is two edits to `vercel-build.sh`: fetch the strips (`scripts/fetch-mdt05.sh`, cached under `.vercel/cache`) and run `detail` after `generate_tiles`, and make `verify_dist` count the tiles listed in `index.json` (`detail.levels`) instead of a full square.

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

The card is the glass panel on the right. The title is the official Spanish name, with the local name underneath when it differs. The large figure is the UIAA altitude. The OSM `ele` sits under it. When the two altitudes differ, the row shows the gap in metres (`écart`). When they are equal, it reads `concordante avec UIAA`. Each figure names its source (the December 1995 UIAA bulletin, or the OpenStreetMap `ele` tag), and the OSM node links to openstreetmap.org. Escape (`KeyboardEvent.code`), the close button, or a click on empty terrain closes the card and leaves the camera where it is. Clicking another summit switches the card. Flight keys keep working while it is open. Personal photos within 500 m of the summit are listed in the card's photos slot (see « Personal photos »).

A glass search field at the top left (hidden on narrow viewports) matches `data/peaks.geojson` on the Spanish name and the local name, ignoring case and accents. A short list opens under the field. Choosing a match flies the camera to that summit and selects it, which opens the card. Escape clears the query, or leaves the field when it is already empty. Keys typed in the field do not fly the camera; `KeyboardEvent.code` flight keys are unchanged outside it.

## GPX tracks (US-11)

Drop one or more `.gpx` files anywhere on the view. While a file is dragged over the window the view darkens and a dashed frame recalls the limits: 20 Mo per file and the box 0,50–0,73° E, 42,57–42,71° N. The « + Importer un GPX » button in the Traces panel opens a file picker (several files at once). `T` (physical key) opens or closes the panel, and does nothing while focus is in a text field. Every file gets a notification at the bottom left: green for an import (it fades after 6 s), red for a refusal (it stays until closed). One dropped file opens its track card; several open the panel. Either way the camera flies to frame the new tracks, pitch −35° with a 15 % margin, from the side it is on.

Reading. `pyren3d-terrain/src/gpx.rs` parses with `roxmltree` (no DTD). Elements are matched by local name, so GPX 1.0 and 1.1 read the same. Each `<trk>` is one track and its `<trkseg>` stay separate (no line between them). When a file has no track point, each `<rte>` becomes a track. `<wpt>` is ignored. A point needs readable `lat` and `lon` in range; points without them are skipped and counted in the notification. `<ele>` and `<time>` are optional. The name is `<trk><name>`, then `<metadata><name>` for a single-track file, then the file name.

Limits and messages, all in French:

| Case | Result |
| --- | --- |
| Over 20 Mo (`File.size`) | Refused before the file is read |
| Over 100 000 points | Refused while parsing: « … plus de 100 000 points. Simplifiez la trace (par ex. avec GPSBabel ou votre appli) puis réimportez-la. » |
| Empty, not XML, or root other than `<gpx>` | « x.gpx n’est pas un fichier GPX lisible. » (or « est vide ») |
| No usable point | « x.gpx ne contient aucun point de trace. » |
| Entirely outside the box | « x.gpx est hors de la zone Maladeta (0,50–0,73° E, 42,57–42,71° N). » |
| Partly outside | Clipped to the box at the crossing points; the card shows « Débordante, rognée · 3,1 km hors emprise » and the row says « rognée ». Statistics cover the part inside |
| Not `.gpx` | Goes to the photo import (see below): JPEG, PNG and WebP are photos, anything else is refused with a message |

Geometry (`pyren3d-terrain/src/track.rs`, unit-tested). Points are projected with the tileset's local projection, clipped to the box (Liang–Barsky, a track that leaves and comes back becomes two parts), then simplified with Douglas–Peucker at 5 m in horizontal local metres. The simplified line is what is stored. To drape, each part is densified so no gap exceeds 20 m and every point takes the heightmap height under it (the same lenient bilinear sample as ground mode). The GPX `<ele>` is not used: the ribbon must sit on the relief that is drawn.

Statistics come from those draped heights, source « MNT Copernicus GLO-30 », and the card says so. Distance is horizontal, summed in local metres (true to about 0.2 % over the box). Heights get a 5-point median, then D+ and D− are accumulated with a 5 m hysteresis: a climb or a descent counts once the height has moved more than 5 m from the last extreme (`ELEVATION_THRESHOLD_M`). Minimum and maximum are on the smoothed series. The point count in the card is after simplification (the GPX count is in its tooltip). The duration shows only when the GPX is time-stamped.

Rendering. Each track is a ribbon of constant pixel width, widened in screen space by `vs_track` in `shader.wgsl`, drawn after the terrain with depth test and no depth write. It is lifted 0.6 m and pulled toward the camera along the view ray (2 m plus 0.4 % of the distance), which does not move it on screen but keeps it above coarse tiles; a ridge in front still hides it. The parts hidden by relief are not drawn (the dashed hidden-part pass of the design is deferred). Colours follow import order: magenta `#F0509B`, violet `#9B7BFF`, sulphur `#F2D649`, lichen `#B6E04A`. At rest 3 px with a 1 px dark edge. The open track keeps its own colour but stands out: 6 px, a brighter tint, a white outline under it, a dark edge, and a 16 px halo at 35 % that pulses slowly in `fs_track` (period 1.6 s, driven by `frame.params.x`); the others fade to 30 %. The open track shows a « D » start and an « A » end (« D/A » for a loop under 50 m), dimmed when a ridge hides them.

Selection. A click on the terrain within 8 px of a visible track, measured against its projected draped points, opens the card; summit labels keep priority. A click on a row of the panel does the same. Escape, the close button, or a click on empty terrain closes it. The track card and the summit card share the right edge and replace each other. Hidden tracks are neither drawn nor clickable, and hiding the open track closes its card.

Track card: colour bar, name, file name and segment count, badges « Local », « Altitudes : MNT » and the clipping flag, then distance, D+, D−, minimum and maximum altitude and point count, the altitude source, and the elevation profile (SVG, area at 22 % in the track colour). Hovering the profile shows « 6,0 km · 3 050 m · pente 21 % » and puts a white marker on the 3D track. « Cadrer la trace » flies to it, « Masquer » hides it, « Supprimer » asks for confirmation.

Traces · Photos panel (left edge, under the search; Traces tab, Photos tab below): eye to show or hide, colour, name, distance and D+, « Local » badge, and a ⋯ menu with Cadrer, Renommer (in place: Enter keeps, Escape cancels) and Supprimer (« Supprimer définitivement « … » ? Elle n’existe que dans ce navigateur. »). « Tout masquer » / « Tout afficher » and « + Importer un GPX » are at the top. Photos have their own tab (see « Personal photos »). The footer shows the browser storage used, for example « 3 traces locales · 0,9 Mo dans ce navigateur ».

### Storage

Tracks persist in IndexedDB: database `pyren3d` (version 2 since US-10; version 1 had only `tracks`), object store `tracks`, key the track UUID, value the `StoredTrack` JSON (`pyren3d-terrain/src/track_store.rs`). A record holds the clipped and simplified line in WGS 84 (6 decimals), name, original file name, colour, visibility, statistics, flags and a `sync` status: `local`, `pending_sync`, `synced` or `sync_error`. Every track is `local` today and carries the « Local » badge. The original GPX text is not kept in the browser. On page load the records are read back and re-draped on the heightmap. If the browser refuses IndexedDB (some private windows), a red notification says imports will not survive the tab.

The viewer only talks to the `TrackStore` trait in `crates/pyren3d-viewer/src/store.rs`. `IndexedDbStore` is the implementation in use, `MemoryStore` the fallback.

Supabase becomes the source of truth for tracks with the account story (US-13); IndexedDB then stays as the offline cache and keeps local imports until they are synced. This pass prepares, but does not wire:

- `SupabaseTrackStore` in `store.rs`: a documented stub that implements `TrackStore` and is never constructed. It carries the project URL (`https://qhqeihwpukhviwmrvhll.supabase.co`) and the publishable key, both public by design (RLS does the protecting; no `service_role` key ever goes in the front end), and returns an error from every method without any network call. Its comments list the PostgREST calls US-13 will make.
- `supabase/migrations/20261201000000_tracks.sql`: the `public.tracks` table (UUID key, `owner` defaulting to `auth.uid()` and cascading from `auth.users`, `source` in `gpx` / `strava`, GeoJSON `MultiLineString` geometry in `jsonb` so PostGIS is not needed, statistics, bounding box, original file name, `created_at` / `updated_at` with a trigger), row level security enabled, and select / insert / update / delete policies restricted to `owner = auth.uid()` for the `authenticated` role. It can be applied as is with `supabase db push` or the SQL editor.
- `StoredTrack::to_supabase_row()`: the row that table expects. A unit test checks its keys against the migration's columns.

### Dev hooks and samples

Two functions on `window` serve screenshots and manual tests:

- `window.pyren3dImportGpxText(name, text)` runs the drop path on a string (size check, parsing, clipping, draping, storage, notification, framing).
- `window.pyren3dTracks()` returns the loaded tracks as JSON (id, name, visibility, selection, statistics, point counts).
- `window.pyren3dImportPhotoUrl(url)` fetches a URL as a Blob and runs the same import path as a drop (size check, type sniffing, EXIF, thumbnail, placement, storage, notification). It returns a Promise that resolves once the photo is queued. The name is the last path segment of the URL.
- `window.pyren3dPhotos()` returns the loaded photos as JSON (id, file, size, date taken, lon/lat/altitude, `placed`, `placementSource`, `nearSummitOsmId`, `sync`, `selected`, `hasThumb`).

`docs/samples/` holds four small generated files: `aneto-normale.gpx` (a rough Besurta → Aneto line, not a surveyed route), `debordante.gpx` (leaves the box to the north and comes back), `luchon.gpx` (entirely outside) and `itineraire-rte.gpx` (a `<rte>` only). A unit test imports them.

## Personal photos (US-10)

**Import.** Drop JPEG, PNG or WebP files on the same drop zone as the GPX files (« Déposez vos traces GPX ou vos photos »: the file type decides), or use « + Ajouter des photos » in the Photos tab of the Traces · Photos panel. Limits: 25 Mo per photo and 200 photos stored; every refusal gets a French notification that names the file (too large, HEIC with the advice to export to JPEG, any other type, unreadable image, limit reached). The bytes are sniffed, not only the name, so a renamed file is judged on what it is. Photos are processed one after the other to bound memory. `T` and the pill « Traces · Photos » open the panel; the Photos tab shows a cyan pastille with the number of unplaced photos.

**EXIF** (`pyren3d-terrain/src/exif.rs`, hand-rolled, no dependency, unit-tested for little and big endian, missing GPS, garbage and every truncation): the JPEG APP1 segment, the PNG `eXIf` chunk and the WebP `EXIF` chunk are read for GPS latitude and longitude (with their N/S/E/W references), GPS altitude (and its above/below flag), and the date (`DateTimeOriginal`, else `DateTime`; `OffsetTimeOriginal` when present). Unreadable or out-of-range values give no position, never a panic. A photo whose GPS is inside the Maladeta box is placed there (source « GPS EXIF »); GPS outside the box, or none, puts it in the « Non placées » list of the Photos tab, with a « Placer » button. The EXIF altitude is shown but the pin sits on the terrain: ground + 2 m.

**Placement.** « Placer » (unplaced) or « Déplacer » (placed), in the panel row, its ⋯ menu or the card, enters the placement mode: a banner « Placement · cliquez sur le relief pour poser la photo » at the top, a crosshair cursor, and a dashed ghost pin under the pointer with the heightmap altitude and the coordinates. A click (not a drag) on the terrain sets the position (source « Placée à la main »); Échap or « Annuler » leaves the mode. The pure part is `pyren3d-terrain/src/placement.rs`: `screen_ray` (inverse view-projection), `intersect_terrain` (ray marching on the heightmap, bisection refinement, the same bilinear `ground_height` as ground mode) and `place_from_ray`, which refuses a hit outside the box (« Hors de la zone Maladeta … ») instead of clamping it, so a pin never lands where the user did not click. The viewer entry point is `App::place_poi(id, kind)` with a `PoiKind` (`Photo`, `GooglePhoto`); **US-14 (Google Photos) reuses it**: those photos arrive unplaced and go through the same mode, banner and ghost, with only their record added in `apply_placement`.

**Pins.** Cyan `#5FD4E6` rounded squares with a camera pictogram, a dark halo and a stem, anchored at ground + 2 m (round orange summits, square cyan photos). They are HTML elements positioned by projection, below the summit labels, hidden when a ridge is in front (the same `occluded_by_ridge` test as the labels, at most 40 re-tests per frame), merged within 24 px into one pin with a count (a click opens the nearest photo of the cluster). A click on a pin opens the photo; the selected pin has a ring. Priority: summit label, then photo pin, then track.

**Photo card** (right edge, 384 px glass, replaces the summit and track cards): the image (the original, the thumbnail while it loads), file name, « Local » badge, position and source (« GPS EXIF · 42,6325° N 0,6575° E » or « Placée à la main · … »), altitude (EXIF, or « MNT » when taken from the heightmap), date taken, « Proche de : <sommet> à 92 m » when a catalogue summit is within 500 m (a click opens the summit card), file size, ‹ › and ← → to browse the placed photos (by date taken, then name; with a photo open, ← → browse instead of strafing), « Déplacer » / « Placer », « Supprimer » with a confirmation (« Elle n’existe que dans ce navigateur. »). The summit card gets « Photos à moins de 500 m (n) » with thumbnails that open the photo.

**Thumbnails** are made in the browser (`createImageBitmap` with EXIF orientation, canvas, ~320 px on the long edge, JPEG 0.8) and stored next to the original.

**Storage.** IndexedDB database `pyren3d`, now version 2: object stores `photos` (the `StoredPhoto` JSON), `photo_thumbs` and `photo_files` (Blobs), keyed by the UUID and written in one transaction. The upgrade creates only the missing stores (`stores_to_create`, unit-tested for 1 → 2, fresh and repeated upgrades), so existing tracks survive. If another tab keeps the old version open the upgrade would wait for it: the page then falls back to memory storage with a notification instead of hanging. Every photo is `local` with the « Local » badge; reloads read them back. `PhotoStore` (`photo_store.rs`) mirrors `TrackStore`: `IndexedDbPhotoStore`, `MemoryPhotoStore`, and an unwired `SupabasePhotoStore` stub (same public URL and publishable key constants, no network call, its comments list the Storage and PostgREST calls).

`supabase/migrations/20261201010000_photos.sql` (to apply after the tracks migration; re-runnable): `public.photos` (owner defaulting to `auth.uid()`, `storage_path` / `thumb_path` constrained to start with `<owner>/`, `placement_source` in `exif` / `manual` / `google_photos`, `source` in `upload` / `google_photos`, `updated_at` trigger), RLS with owner-only select / insert / update / delete for `authenticated`, the private bucket `photos` (25 MiB, JPEG / PNG / WebP) and `storage.objects` policies limited to the folder `<uid>/`. `StoredPhoto::to_supabase_row(owner)` is the row; a unit test checks its keys against the migration. `taken_at` is sent with the recorded offset, or as UTC when the camera wrote none.

**Summit labels** now keep clear of every open panel: the left Traces · Photos panel or its pill, the search field, the right card (summit, track or photo), the placement banner, the mode pill and the ground HUD. Their rectangles are measured in the page each frame (`blocked_rects`); a label whose text box would touch one moves or becomes a dot, and a summit whose anchor is under one is not drawn (`LabelLayout::set_blocked`, unit-tested).

### Deferred

- **Linking a photo to a track by time (« Pendant : <trace> »).** The stored track keeps only its total duration, not its point times, so there is nothing to compare a photo's timestamp with. Doing it needs the times in `StoredTrack` (a track storage change), which this story was told not to make. Photos already keep `taken_at` and its offset for when tracks do.
- From the designer's photo screens, not in the story scope: the viewing cone, « Aligner la vue » with the photo / relief fade, drag handles for direction, « Placer les n à la suite » and the suggestion to reuse a nearby photo's position.
- Sync (US-13) and Google Photos (US-14).

## Not in this pass

The heading tape and minimap of the designed HUD, and touch controls come later. For GPX tracks: parsing in a Web Worker, the dashed pass for hidden parts, direction chevrons, hover widening and the hover tooltip on the 3D track (with the matching profile cursor), duplicate detection, changing a track's colour, summits marked on the profile, and the Supabase sync itself (US-13).
