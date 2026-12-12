# Pyrénées 3D

A browser view of the Pyrenees. This repository is the Maladeta massif MVP: a native tool that turns one Copernicus DEM tile (and, near the camera, the IGN MDT05) into a static heightmap quadtree, and a WebGL2 viewer that renders it.

The viewer keeps the canvas, the flight controls, ground walking, summit labels, the summit card, desktop search, imported GPX tracks, family photos (visible to every visitor), an optional Supabase account that syncs uploads, and the Copernicus credit.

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

### Re-draping trails and tracks on fine tiles (US-23)

Trails (US-19) and GPX tracks (US-11) are draped on the height tiles loaded at that moment, often only the GLO-30 base. When a finer tile arrives (or a tile leaves: eviction, a lower « Détail du relief »), the stretches it touches are draped again: each line is cut into spans of 16 segments that remember the coarsest and finest quadtree level behind their heights, the spans a tile makes stale are queued, and at most `REDRAPE_POINTS_PER_FRAME` (1 024) height samples are taken per frame (`pyren3d-terrain/src/redrape.rs`, unit-tested; frame side `app_redrape.rs`). Only the re-draped trails' segments are rewritten in the GPU buffer; the replay's metre samples follow without moving the playhead. A track's statistics and profile stay those of its first drape, so the figures do not jitter while tiles stream. `window.pyren3dTrailsInfo().redrape` exposes the counters: re-draped segments, pending spans, and the largest |line − ground| (`maxGapM`, without the 0.6 m ribbon lift) on up to 2 000 evenly spread points, for trails and tracks.

## Orthophotos PNOA (US-17)

The terrain is draped with the IGN Spain PNOA orthophotos, fetched **at run time by the browser** from the official WMTS; nothing is baked into the repository or the deploy. Details in [`docs/pnoa.md`](docs/pnoa.md).

- Endpoint `https://www.ign.es/wmts/pnoa-ma` (KVP only), layer `OI.OrthoimageCoverage`, style `default`, JPEG, tile matrix set `GoogleMapsCompatible` (EPSG:3857, 256 px). URL: `…/pnoa-ma?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&LAYER=OI.OrthoimageCoverage&STYLE=default&FORMAT=image/jpeg&TILEMATRIXSET=GoogleMapsCompatible&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}`. CORS `*`, cached a year by the browser.
- Licence CC BY 4.0 scne.es. While a photo is on screen the credits add `PNOA cedido por © Instituto Geográfico Nacional de España` (`lang="es"`); hidden in « Relief » or when no photo shows.
- Zoom per terrain tile: texels no larger than the tile's mesh spacing nor a screen pixel at its distance, capped at z18 (≈ 0.44 m/px) and at a 6 × 6 grid of WMTS tiles, with hysteresis; zooms drop globally if the visible set would not fit the cache. A loaded coarser parent is drawn while the wanted zoom loads.
- French side: the olive/khaki placeholder (large flat olive blocks, black border line) is detected per tile and becomes zero coverage, feathered over 16 px; the IGN France photo fills it (below), and the stylised relief shows only where neither service has a photo. Failures retry with back-off (2 s, 8 s, 30 s, then 15 min) and a breaker pauses fetching after 8 failures in a row.
- Cache: one texture array, 64 MiB (32 MiB on weak GPUs or narrow screens), at most 256 tiles, LRU, never evicting a tile drawn this frame; 6 requests in flight, stale ones aborted.
- « Habillage » panel (bottom right, above « Détail du relief », desktop only): Photo / Mélange (0–100 % slider) / Relief, **default Photo**, kept in `localStorage` (`pyren3d.habillage`). Switching only animates the mix (200 ms), no reload. Labels take a 4 px halo over the photo. Dev hooks: `window.pyren3dSetHabillage(mode, mix?)`, `window.pyren3dHabillage()`, `window.pyren3dOrthoInfo()`.

## Orthophotos IGN France (US-17b)

North of the border PNOA has only a placeholder; there the terrain takes the IGN France orthophotos (BD ORTHO, « Photographies aériennes »), also fetched **at run time by the browser**. Details in [`docs/ign-france.md`](docs/ign-france.md).

- Endpoint `https://data.geopf.fr/wmts` (KVP), layer `ORTHOIMAGERY.ORTHOPHOTOS`, style `normal`, JPEG, tile matrix set `PM_0_19`: the same Web Mercator grid as PNOA's `GoogleMapsCompatible`, so one (z, col, row) is the same ground in both. CORS `*`. Requested only for tiles reaching north of 42.66° N, at the zoom PNOA uses (≤ z18).
- Outside its coverage the service answers 404 (« no French photo », not a failure); outside France but inside its coverage it draws pure white, detected per tile (whole-white tiles, or large edge-connected pure-white areas cut by a straight line; snowfields keep their photo).
- Border rule: **PNOA wins wherever it has photo**, IGN France fills only what PNOA lacks (`w_fr = cov_fr × (1 − cov_pnoa)`), composited on the CPU into the tile's one texture layer; the PNOA 16 px feather softens the seam.
- Separate retries and breaker: IGN France failures or 404s never pause PNOA. If IGN France is down, the French side shows the relief as before.
- Licence Ouverte / Open Licence Etalab 2.0. While a French photo is on screen the credits add `© IGN – Photographies aériennes` (`#credit-ign-fr`, `lang="fr"`). `window.pyren3dOrthoInfo()` adds `frenchLoaded`, `frenchNoData`, `frenchFailed`, `frenchOnScreen`, ….

## Végétation et rochers (US-21)

Procedural trees (pin à crochets, sapin, hêtre, pin sylvestre, snags), blocks, scree and névés near the ground, placed deterministically per 256 m tile from the orthophoto the terrain shows (classified in 2 m cells), OSM areas and an altitude / slope / aspect model. Details in [`docs/vegetation.md`](docs/vegetation.md).

- Switch « Végétation et rochers » with Densité Léger / Moyen / Complet in the « Habillage » panel, on and Complet by default, stored in `localStorage` (`pyrenees3d.vegetation`, `pyrenees3d.vegetation.densite`). Key **V** (`KeyV`, every mode; not with Ctrl/Alt/Meta nor in a text field).
- LOD: trees full to 80 m, simplified to 250 m, impostors to 1 500 m (3 000 m when the frame budget holds); Vol × 0.8, Carte × 0.7; dithered fades with hysteresis; nothing at all from 1 500 m above ground. At most 32 draw calls and 45 000 instances; an automatic regulator simplifies (never switches off) when frames get slow.
- OSM water, glacier, scree, rock, forest and road outlines: `assets/osm-areas.geojson`, loaded with the trails under the same ODbL credit and kept for US-22. Built by `tools/extract_osm_areas.py` (see the doc).
- Dev hooks: `window.pyren3dVegetationInfo()`, `window.pyren3dSetVegetation(on, densite?)`.

## Mode Trail (US-22)

A runner on the relief, in third person. **R** (`KeyR`) enters from Carte, Vol or Au sol and goes back; the mode pill has a fourth segment « Trail » and **G** cycles Carte → Vol → Au sol → Trail. Details in [`docs/trail.md`](docs/trail.md).

- **Rejeu** replays a visible track at its recorded pace (Space, J / K for 0.5× to 64×, ← / → by 1 %, Home), or at Tobler × 2 when it has no timestamps (« Allure estimée »); stops over 60 s are played in 2 s from 2×; the sun follows the track's time within daylight. « Rejouer » ▶ on the track rows and card opens it.
- **Course libre**: ZQSD / WASD or arrows relative to the camera, Shift to run; Tobler × 2 (2.8 m/s on the flat, Shift × 1.5 up to 5 m/s), refused beyond 50° up or down, stopped by lakes and the map edge, × 0.7 on glaciers; snapping to the OSM trails within 8 m (**I**). Au sol is unchanged.
- Chase camera (drag to orbit, wheel or + / − for 3 to 15 m), trees fading around the runner, a dock above the mode pill, settings in `localStorage` (`pyrenees3d.trail`). Dev hooks: `window.pyren3dTrailInfo()`, `window.pyren3dTrailSet({...})`.
- **Réaliste** (US-25, third position of **B**: Rejeu → Course libre → Réaliste): same keys as the Course libre, but the speed comes from the physiological model of the runner's profile at a fixed effort (middle of zone 2), with the slope, the altitude and the technicity; one-line readout in the dock (allure, FC, zone, glycogène, altitude, pente, VO2 decline, technicity). Without a profile the « Mon profil » form opens (also in the account row of the Traces panel). Model, sources and every hypothesis: `crates/pyren3d-terrain/src/physio/` and `modele-physio.v1.json`; storage and consent: [`docs/supabase-auth.md`](docs/supabase-auth.md), section 9. Dev hooks: `window.pyren3dProfilInfo()`, `window.pyren3dProfilOpen()`, `window.pyren3dProfilSet({...})`, `window.pyren3dTrailSubmode(sub?)`; `?profil=dev-compte` (dev only) emulates an account with an in-memory server.
- Runner: « Universal Animation Library » by Quaternius (CC0 1.0), trimmed to `assets/runner.glb` (7 136 triangles, 25 joints, 4 clips, 427 KB) by `tools/build_runner_glb.mjs`, which also adds a cap and bakes the trail outfit's colours (authored in the script; still CC0, no other asset). Credits in [`crates/pyren3d-viewer/assets/CREDITS.md`](crates/pyren3d-viewer/assets/CREDITS.md).

## Météo (US-30)

Live weather from Open-Meteo (CC BY 4.0, free non-commercial tier), or one of five scenarios taken from real hours (« Beau froid », « Chaud », « Vent fort », « Pluie », « Neige »), chosen in the « Météo » block of Habillage (`localStorage` `pyren3d.meteo.choix.v1`; « Du jour » by default). Details in [`docs/meteo.md`](docs/meteo.md).

- The browser asks `api.open-meteo.com` directly (no key, CORS), one request per 0.1° cell, cached 1 h in `localStorage` (`pyren3d.meteo.cache.v1`), throttled; offline: last cache with its age, else « Beau froid » and a message.
- Scene: cloud cover dims and greys the US-18 light (the sun stays where the hour puts it), denser haze, rain or snow around the camera, wind in the trees (off at the vegetation regulator's tier 2).
- Model: temperature at altitude by 6.5 °C/km; wet rock and scree +0.05 on the technicity, fresh snow above the 0 °C isotherm counted as snow (Réaliste and Découvrir); heat raises the cardiac drift (displayed HR only, Ḗ unchanged); wind chill « ressenti » is an indicator. Constants: `crates/pyren3d-terrain/src/weather/meteo.v1.json`.
- Credit « Données météo : Open-Meteo.com (CC BY 4.0) » wherever a value shows. Dev hooks: `window.pyren3dMeteoInfo()`, `window.pyren3dMeteoSet({ mode, scenario, offline, inject, clearCache, series, reducedMotion })`.

## Sac et alimentation (US-28)

**O** (`KeyO`, every mode; ignored in a field and with Ctrl, Alt or Meta) opens or closes the Sac: forecast banner at the reference altitude with the Open-Meteo credit, then Vêtements (US-31) / Alimentation / Eau (US-29), « Masse du sac », « Apport prévu » against the published landmark (30–60 g/h, up to 90 g/h with glucose + fructose beyond 2 h 30) and « Partir en Réaliste ». Details in [`docs/sac.md`](docs/sac.md).

- Articles typed by the user from the packaging (name, carbohydrates per portion, glucose or glucose + fructose, mass, quantity), or copied from the US-38 catalogue; no default value. Visitor: `localStorage` `pyren3d.sac.v1`, never sent; account: also the `public.sac` row (owner-only RLS, `supabase/migrations/20261211170000_sac.sql`); the local copy keeps working when the table or the network is missing.
- Réaliste: « Manger » takes one portion of the run's stock; after 15 min it is absorbed at most at 60 g/h (90 g/h for glucose + fructose after 2,5 h) and spares the glycogen 1 for 1, never above the use of the moment; hatched zone in Énergie for the grams being absorbed; reminder after 45 min without carbohydrates (can be turned off); « Réserves basses (25 %) · Sac : O »; « Glucides pris » in the bilan. Découvrir's « Ravitaillement nécessaire » counts the packed carbohydrates (times unchanged).
- Dev hooks: `window.pyren3dSacInfo()`, `window.pyren3dSacOpen(bool)`, `window.pyren3dSacSet({ articles, rappel, duree_h, clear })`, `window.pyren3dSacEat(index)`, `window.pyren3dRealisteSet({ advance_s, moving })`; `?sac=dev-compte` / `?sac=dev-sans-table` (dev only) emulate an account with an in-memory or a missing table.

## Hydratation (US-29)

No new key: the Eau column of the Sac (**O**) lists the containers typed by the user (« Flasque × 2 · 0,5 L chacun · pleins au départ », capacity, quantity, optional empty mass); water (1 kg/L) and empty containers count in « Masse du sac » and, in the Réaliste, the live carried mass (food left + water left + containers) feeds the Minetti load. Details in [`docs/hydratation.md`](docs/hydratation.md).

- Sweat `taux × g_T × g_I × g_V`: the profile's optional rate (0,3–3,0 L/h, its apparent temperature and zone; empty: 1,0 L/h « à mesurer », PO 6.10), factors equal to 1 in the measured conditions, piecewise linear and recalibrable in `modele-physio.v1.json`; `g_V` from the clothing (US-31: above 1 only when over-dressed).
- Fluid balance in the Réaliste (pauses excluded): drift ×1 (all replaced) to ×2 (nothing drunk), Hamilton et al. 1991, on top of the weather's factor; beyond −2 % of body mass the intensity cap loses 3 % of VO2R per point (hypothesis). HUD « Eau 0,6 L » and « Hydratation −0,8 % »; pills « Déshydratation … », « Point d'eau · Remplir : O », « Flasques vides »; « Eau bue » and the sweat loss in the bilan.
- Water points (`assets/water-points.geojson`, `tools/extract_water_points.py`, © OpenStreetMap ODbL): springs, taps, refuges with `drinking_water=yes`; shown only in the Trail Réaliste within 500 m; « Remplir » at 15 m (20 s per container); a spring without the tag is « potabilité non garantie ». Découvrir: « Point d'eau sur le parcours » (15 m).
- Account: `public.sac.contenants` and `public.profil_physio.sweat_*` (`supabase/migrations/20261211200000_hydratation.sql`); the app keeps working without them.
- Dev hooks: `pyren3dSacSet({ contenants })`, `pyren3dSacDrink()`, `pyren3dSacRefill()`, `pyren3dWaterInfo()`, `pyren3dRealisteSet({ goto_water, offset_m })`, `pyren3dDecouvrirSet({ filters: { water } })`, `pyren3dProfilSet({ fields: { sweat_rate, sweat_temp, sweat_zone } })`; `pyren3dSacInfo()` reports the run's water.

## Vêtements et bilan thermique (US-31)

No new key: the Vêtements column of the Sac (**O**) lists the layers typed by the user (name, type, mass, « Imperméable », optional clo, worn at the start via a switch); « clo indicatif · à confirmer (ISO 9920) » — the defaults per type are ASHRAE garment values, named hypotheses in `modele-physio.v1.json`. Every layer, worn or packed, counts in « Masse du sac » and in the live carried mass of the Réaliste. Details in [`docs/vetements.md`](docs/vetements.md).

- Thermal balance (simplified v1, hypothesis): effective insulation of the worn layers (plain sum, wetted by rain unless a waterproof layer is worn, corrected for wind and speed, ISO 7933 / 9920 program) against IREQ_min / IREQ_neutral of ISO 11079 (Holmér's program) at the US-25 metabolism and the US-30 weather; domain ≤ +10 °C. States Froid / Confort / Chaud with a 30 s dwell.
- Effects (page, « volontairement doux »): Froid → Souffle recharging 30 % slower, « Vous avez froid » (HR and cap unchanged); Chaud → `g_V` up to 1,5 on the US-29 sweat (stronger drift through the water balance only).
- Réaliste: « Thermique : confort / froid / chaud » next to Eau; « Mettre / Retirer » in the Sac stands the runner 30 s (one at a time, not in pause); the bilan adds time in Froid / Confort / Chaud and the layer changes. Sac bar « Isolation portée vs requise (ISO 11079) · à l'effort prévu » (zone 2, the forecast's most demanding hour) or « hors domaine IREQ (> 10 °C) ». Clothing never changes the US-24 outfit colour and is never broadcast (PO 6.11).
- Account: `public.sac.vetements` (`supabase/migrations/20261211220000_vetements.sql`, nullable); the app keeps working without it.
- Dev hooks: `pyren3dSacSet({ vetements })`, `pyren3dSacLayer(index)`; `pyren3dSacInfo()` reports `vetements`, `clothing` and `isolationBar`; `pyren3dRealisteInfo().physio.thermal`.

## Sortie, autoplay, bilan et fantôme GPX (US-32)

In Trail · Réaliste a run has a lifecycle (Prête / En cours manuel ou autoplay ×m / En pause / Terminée) and a single 1 s physiological step shared by hand, the autoplay and the ghost, so ×1 and ×50 give the same figures. **Y** launches the autoplay along the US-27 route of « Partir en Réaliste » or the active track (×1 ×2 ×5 ×10 ×20 ×50 with **J / K**, a direction key takes the hand back), **X** ends (confirmation, X twice), **Espace** pauses. Automatic policies (Sac plan, drinks ≤ loss every 15 min, refills at potable points, layers after 5 min) with pauses on alert, or « Me demander ». End-of-run bilan screen (six figures, zones, altitude / HR / energy chart, nutrition, water, thermal, events, Découvrir estimate, « Comparer à cette trace »), one `localStorage` slot (≤ 500 points), nothing in the account. « Générer un fantôme (GPX) » (Découvrir card, Sac) and « Exporter le fantôme (GPX) » (bilan) write a marked GPX 1.1 (one point per simulated second, optional `gpxtpx:hr`), re-imported as a local « Fantôme » track. Beyond ×1 the multiplayer freezes the runner (« Trail · Autoplay »). Details in [`docs/sortie.md`](docs/sortie.md) and [`docs/fantome.md`](docs/fantome.md).

## Matériel d'alpinisme (US-34)

No new key: the Sac (**O**) adds « Matériel technique » under Vêtements — crampons, piolet, bâtons, each « Emporté » with a typed mass (0,90 / 0,50 / 0,40 kg proposed, hypotheses), counted in `carried_kg` to the gram (« Masse du sac 3,9 kg dont matériel 1,8 kg »). In Trail Réaliste, glacier (OSM), snow and the model's névés (US-21 Relief rule) and frozen ground (T ≤ 0 °C and snow or wet ground) are read with θ, the steepest terrain slope over 25 m: without the gear the runner slows (+0,30 / +0,40, 0,6 m/s), then the step is refused (glacier > 10°, frozen > 15°, snow > 30° without crampons; > 30° / > 40° without piolet; the US-22 50° rule stays first); in crampons, walking at 1,2 m/s at most. Gestures by buttons (chausser 2 min, déchausser 1 min, piolet / bâtons 15 s, standing still); the autoplay and the ghost put the gear on and take it off themselves (150 m / 300 m hysteresis), pause on alert or stop « Partiel » when it is missing; bilan grandeur « Matériel », GPX « Matériel : … » and `<p3d:materiel>`; Découvrir badges « Crampons », « Crampons + piolet », « Crampons selon météo », filter and « Matériel manquant dans le Sac ». Bâtons: mass only (PO 34.1 A). Account: `public.sac.materiel` (`supabase/migrations/20261212100000_materiel.sql`); the app keeps working without it. Details in [`docs/materiel.md`](docs/materiel.md).

## Météo évolutive en cours de sortie (US-35)

During a run (by hand, autoplay ×1 … ×50, ghost) the weather evolves hour by hour from a series frozen at the start (PO 35.1 A: by hand too, no call during a run): the cached Open-Meteo forecast (now 12 past + 48 hours per cell, bilinear between cached cells) or one of nine scenarios from real days (`scenarios-meteo.v2.json`: the five US-30 ones on 48 h and « Averse orageuse d'après-midi », « Crête : vent et neige », « Éclaircie matinale et dégel », « Pluie puis regel » at the Renclusa cell). Interpolated in f64 inside the shared 1 s step (wind by the shortest arc, precipitation centred on its hour), phase snow / rain at 0 / 2 °C at the runner, soil humidity H (grip +0,05 × H, drying 3 h / 8 h / none), fresh snow (1 mm in 6 h), the US-34 frozen state appearing during the run; scene by uniforms (cloud light, Koschmieder haze, particle mix limited to 10 %/s, wet ground, lightning ≤ 1 per 8 s for live storm codes, none with reduced motion); pill with a 60 min trend, « Orage annoncé dans 30 min », the Sac's hourly band (start → arrival + 2 h, crampons pictogram, « Gel prévu au-dessus de … »), bilan « Météo rencontrée », ghost « Météo » line, GPX sentence with the issue time or the source day, `p3d:meteo` and `p3d:prevision`. Details in [`docs/meteo.md`](docs/meteo.md).


## Ravitaillement aux refuges (US-36)

Water and carbohydrates at the US-20 refuges in the Trail Réaliste, by type, sourced guarding season (`refuges-saisons.v1.json`: Renclusa and Cap de Llauset all year, Portillon 14 May – 18 Oct 2026, Vénasque « selon conditions » → « Ouverture non vérifiée », Artiga de Lin not verified) and service hours 7 h – 21 h (designer hypothesis) at the simulated date and time. Card in the 30 m radius (40 m hysteresis): « Remplir l'eau · 2 min 40 », « Eau et ravitaillement · 10 min 40 », « Ignorer » (Échap), progress bar, immobile stops; non-guarded huts point to a source within 100 m. The Sac's « Au refuge » articles (consumed on site → US-28 absorption, carried → `carried_kg`), autoplay and ghost policies (refill under 75 %, resupply when planned, alerts for unverified or closed refuges), counters and bilans that keep sources and refuges apart, Découvrir badge « Ravitaillement possible ». Details in [`docs/refuges.md`](docs/refuges.md).
## Destination au clic et panneau d'actions (US-37)

In Trail Réaliste a click (5 px at most; a drag turns the camera) poses a provisional pin: route on the US-19 graph weighted by the US-25 time at the current zone (A*), straight draped approach off trail to the 8 nearest graph points within 1 km (PO 37.1 A, slope 50°, lakes, gear, DEM checks; lake pins slide to the shore within 50 m), glass preview card with « ≈ » then the simulated arrival time, « Aller ici » → US-32 autoplay (PO 37.2 A, ×1 from the manual), waypoints (≤ 10), « Revenir au départ » (« Autre chemin »), « Choisir sur la carte » view, destination kept when a direction key takes the hand back. Dock effort slider (Z1–Z5 + Relance) and a rail Boire / Manger / Vêtement / Crampons / Piolet / Bâtons / Ravitailler calling the Sac's functions. No new key, nothing broadcast. Details in [`docs/destination.md`](docs/destination.md).

## Catalogue d'équipements et de ravitaillement (US-38)

Real products (26 verified entries: gels, drink mix, purée, bar, flasks, reservoir, Katadyn filters, jackets, base layer, crampons, ice axes, poles) in a static versioned file `crates/pyren3d-viewer/donnees/catalogue-equipements.v1.json`, fetched at runtime (never compiled into the wasm, never in Supabase), checked by `npm run catalogue:verifier` and by `cargo test`. Every « + Ajouter » of the Sac opens the Catalogue drawer (state « Prête » only): case- and accent-insensitive search by word start, category and brand chips, « − n + » counters (caps 99 / 9, 5 s undo), « Récents » in `localStorage`, « + Personnalisé (saisie manuelle) », tooltips with the source as text; no logo, link, price or ranking. Each line of the Sac is a copy (`origine`, `reference`, `modifie`) with « Appliquer · Garder » when a newer revision changed its entry. A filter in the Sac makes « Remplir et filtrer » at an untagged source (PO 38.1 A, autoplay and ghost too); gear counts on its usages only (crampons without « pente raide » do not lift the US-34 refusal). Details and the procedure to add an article in [`docs/catalogue.md`](docs/catalogue.md).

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

The opening view is 42.712°N, 0.660°E, 4100 m, heading 185° (0 is north, 90 is east), pitch −10°, field of view 55°. It looks south from the north side of the Besurta toward the Aneto. Since US-16 it opens in **Map** mode (see below); `#cam=lon,lat,height,heading,pitch` still poses the camera, as a map camera (a pitch above −10° is brought to −20°).

The table below is **Vol** (free flight). Keys are physical positions (`KeyboardEvent.code`), so the same keys work on AZERTY and QWERTY.

| Key | Action |
| --- | --- |
| W / S, or up / down | Fly along the view direction |
| A / D, or left / right | Strafe |
| E or Space / Q or C | Up / down |
| Shift / Alt | ×3 / ×0.25 speed |
| H | Return to the opening view |
| Left drag | Look |
| Right drag, or Shift + left drag | Slide sideways and up / down |
| Wheel | Dolly along the view |
| Double-click | Fly to the terrain point |
| G, or 1 / 2 / 3 | Cycle Carte → Vol → Au sol, or pick Vol / Au sol / Carte |
| N, or the compass | Back to north |
| T | Open or close the Traces · Photos panel |
| Left / right (photo open) | Previous / next photo instead of strafing |

Speed is `clamp(0.5 × height above ground, 20, 1200)` metres per second. The camera stays at least 25 m above the loaded terrain and at most 7000 m above the local origin. Which tiles are drawn depends on distance to each tile, including height above a reference elevation, so a high viewpoint stays on a coarse level. Every tile is still downloaded up front; the selection only changes the draw set.

### Ground mode

`G` cycles Carte → Vol → Au sol; `1` selects flight, `2` ground and `3` the map (physical keys, so the AZERTY `&`, `é` and `"` keys). The Carte | Vol | Au sol pill at the bottom centre does the same. On foot:

| Key | Action |
| --- | --- |
| W / S, or up / down | Walk forward / back (Z / S on AZERTY) |
| A / D, or left / right | Step sideways (Q / D on AZERTY) |
| Shift | Run, ×3 |
| Drag | Look around (no pointer capture since US-16) |
| H | Back to flight at the opening view |

The eye is 1.7 m above the heightmap: the finest loaded tile under the walker, bilinear between posts. A nodata post is left out of the blend; a cell with no data falls back to the next coarser tile, then to the last ground walked on. Rising ground lifts the eye at once and falling ground lowers it over 0.15 s, so the eye is never below ground + 1.7 m. The pace is 1.4 m/s, 4.2 m/s with Shift, normalised on diagonals and scaled by frame time. Uphill it is multiplied by `clamp(1 − slope / 45°, 0.3, 1)`, and a step steeper than 50° is refused (the HUD says `Pente trop raide`). The walker stays inside the tileset box (0.50–0.73°E, 42.57–42.71°N). Pitch is limited to ±85° and the field of view is 70°.

Flight to ground drops onto the terrain under the camera over 1.5 s, pulled into the box first (the opening view at 42.712°N lands on the northern edge), with the pitch levelled. Ground to flight rises vertically to 300 m above the ground over 1.2 s, pitch −20°, field of view back to 55°. Choosing a summit in search while on foot switches to the map and flies there. On foot a click on the terrain does not close the summit card; Escape closes it. The HUD at the bottom left shows the position, the ground altitude, the slope under the feet (with ↗ / ↘ along the heading), and the pace. Camera keys do nothing while focus is in the search field or any other text field. The walking logic is `pyren3d-terrain/src/ground.rs` and is unit-tested.

Snow in the shader is decorative and on by default. It is not a glacier map.

## Navigation : mode Carte (US-16)

Le viewer s’ouvre en mode **Carte**, à la manière de Google Earth : la caméra tourne autour d’un point du relief au lieu de voler à la première personne. Le sélecteur en bas au centre a trois segments, **Carte · Vol · Au sol** ; `G` les parcourt dans cet ordre, `1` = Vol, `2` = Au sol, `3` = Carte. Les transitions sont animées et ne passent jamais sous le sol.

| Geste | Carte (défaut) | Vol libre | Au sol |
| --- | --- | --- | --- |
| Glisser (clic gauche) | Déplacer la carte : le point saisi reste sous le curseur | Tourner le regard | Tourner le regard, sans capture du pointeur |
| Glisser clic droit, ou Maj + glisser | Tourner (horizontal) et incliner (vertical) autour du point saisi | Déplacer latéralement | — |
| Molette, pincement du pavé tactile, `+` / `−` | Zoomer vers le point sous le curseur (ou le centre) | Avancer ou reculer (molette) | — |
| Double-clic | Voler jusqu’au point (centré, deux fois plus près) | Voler jusqu’au point | — |
| ZQSD / WASD / flèches | Déplacer la carte | Se déplacer | Marcher |
| Maj + ← / → | Tourner autour du point au centre de l’écran | — | — |
| Maj + ↑ / ↓ | Incliner (↓ vers la vue de dessus) | — | — |
| Boussole (clic) ou `N` | Revenir au nord en tournant autour du centre | Revenir au nord | Revenir au nord |
| `?` | Afficher ou masquer les « Commandes » | idem | idem |

- **Inclinaison** : de 8° de la verticale (presque vue de dessus, tangage −82°) à 80° de la verticale (rasante, 10° sous l’horizon, tangage −10°), jamais au-dessus de l’horizon. Glisser vers le bas (ou Maj + ↓) incline vers la vue de dessus.
- **Altitude** : plafond de 8 000 m (altitude absolue de l’œil), plancher à 5 m au-dessus du relief.
- **Double-clic** : vol animé (accélère puis ralentit), jamais un saut ; durée `clamp(0,8 + 0,22 × √distance_km, 0,8, 1,5)` s, soit 0,8 à 1,5 s (0,2 s avec `prefers-reduced-motion`). Le point arrive au centre, deux fois plus près. La collision (5 m, crêtes) s’applique à chaque image. Tout geste de navigation (appui, clic, molette, ZQSD, flèches, + / −, N, G, 1 / 2 / 3, H, Espace, C, Échap) arrête le vol sur place.
- **Zoom** : multiplicatif (`distance × exp(molette)`), entre 30 m et 40 km du point visé. Les `deltaMode` lignes (×33 px) et pages (×hauteur) sont ramenés en pixels, chaque événement est borné, et Ctrl + molette (pincement dans Chrome et Firefox) zoome la carte sans zoomer la page.
- **Inertie** : après un déplacement, une rotation ou un coup de molette, le mouvement continue et s’amortit (constante de temps 0,2 s) ; il s’arrête toujours avant 1 s. Un nouvel appui l’arrête.
- **Clic droit** : pas de menu contextuel sur le relief ; le clic du milieu ne lance pas le défilement automatique.
- **Collision** : l’œil reste au moins 5 m au-dessus du relief, et le segment œil → point saisi ne traverse pas de crête (la caméra est relevée, ou inclinée vers la vue de dessus pendant une rotation). Le pivot est toujours un point du relief. La contrainte (avec le plafond de 8 000 m) s’applique après chaque geste, pas d’inertie, zoom, animation et changement de mode. Exception : pendant le retour au nord, seuls les 5 m et le plafond sont vérifiés, pour garder l’inclinaison et l’altitude.
- **Boussole** : en haut à droite, verre comme le reste de l’interface ; l’aiguille montre le nord. Elle se décale à gauche quand une fiche est ouverte à droite. Un clic ou `N` revient au nord en 600 ms (ease-out cubique `1 − (1 − t)³`, 300 ms avec `prefers-reduced-motion`) sans changer le point visé, l’inclinaison ni l’altitude.
- **Commandes** : le bouton « ? » sous la boussole, ou la touche `?`, ouvre l’aide, en français, avec les gestes du mode actif. Elle s’affiche seule à la première visite (`localStorage` `pyrenees3d.commandes.vuee`) et se ferme avec ×, Échap ou un clic à côté.
- **Vue enregistrée** (lien magique, US-13) : `SavedView` porte désormais `mode` (`carte`, `vol`, `sol`) en plus de `ground`. Une vue enregistrée avant US-16 n’a pas de `mode` : elle revient en Vol (ou Au sol si `ground`), son sens d’origine.

Les calculs sont dans `pyren3d-terrain/src/map_camera.rs` (fonctions pures, testées) ; `pyren3d-viewer/src/app_map.rs` relie les événements DOM. La caméra Carte est la même caméra que le vol (œil, cap, tangage) rendue par la même `camera_view_proj` main gauche ; seuls les gestes changent. Déplacer : `E' = G − t·r` avec `r` le rayon sous le curseur et `t = (G.y − E.y) / r.y` (altitude conservée). Tourner : `E' = P − d·r(curseur, nouvelle orientation)`, `d = |E − P|`. Zoomer : `E' = P + (E − P)·k`.

## Account and sync (US-13)

One user, magic-link login, no passwords, sign-ups closed. Uploaded family photos are visible to every visitor, signed in or not. Tracks stay private to their owner. Without an account, local imports stay in IndexedDB with a dotted « Local » badge; with one, Supabase is the source of truth for that owner's writes and IndexedDB is the offline cache.

### How it is built

| Piece | Role |
| --- | --- |
| `crates/pyren3d-viewer/auth.js` | The JavaScript bridge. Loads supabase-js **2.120.0** (official client, pinned, from `https://esm.sh/@supabase/supabase-js@2.120.0`) on first use, keeps the session in `localStorage` (supabase-js default, refreshed automatically), and exposes `window.pyren3dBackend` (OTP request, `verifyOtp` / `setSession`, `signOut`, PostgREST select / upsert / delete, Storage upload / download / remove). Every call returns JSON and never throws. No bundler: Trunk copies the file. |
| `src/backend.rs` | The wasm-bindgen side of that object. The project URL and the publishable key are in `src/store.rs` and passed to `init`. |
| `src/store.rs`, `src/photo_store.rs` | `TrackStore` / `PhotoStore`: IndexedDB (cache), memory (fallback) and now `SupabaseTrackStore` / `SupabasePhotoStore` (live tables, public `photos` bucket for reads). |
| `src/sync.rs` | Pull after sign-in, push, retry, sign-out cleanup. Talks to the page through two event queues. |
| `src/account.rs`, `src/app_account.rs` | State, sign-in window, account row, sync offer, service banner, saved view, debug hooks. |
| `pyren3d-terrain` `account.rs`, `account_ui.rs` | The pure logic and the markup, unit-tested natively. |

Only the publishable key (`sb_publishable_…`) is in the repo. The legacy JWT anon key, a `service_role` key or any secret key must never be added. This story creates no other table, function or scheduled job.

supabase-js is loaded on every visit so the family album can be fetched without a session. If it cannot be loaded (offline, blocked) the viewer still shows the relief, the summits and the local copy; « L’espace en ligne ne répond pas » appears when a session was stored, and the « Service en pause » card when a login is attempted.

### Login

1. « Se connecter » (account row of the Traces · Photos panel, or « Se connecter pour synchroniser » in its foot when there are local imports) opens a 400 px glass window over the dimmed view. Escape, ×, a click on the dimmed view or « Continuer sans me connecter » close it.
2. A malformed address shows « Saisissez une adresse e-mail complète » under the field, with no network call. Otherwise the button reads « Envoi… » and is disabled, and the app calls `signInWithOtp({ email, options: { shouldCreateUser: false, emailRedirectTo: <origin>/ } })`.
3. The camera, mode, panel, tab and open card (summit, track or photo) are saved to `localStorage` (`pyren3d.authView`, **not** `sessionStorage`: the link usually opens in another tab) with a one-hour lifetime, like the link.
4. « Vérifiez vos e-mails », with « Renvoyer (0:42) » (60 s countdown) and « Changer d’adresse ». **An address with no account, or one the built-in SMTP refuses, gets the very same screen**: the app never says which addresses have access.
5. Too many requests: « Un nouveau lien pourra être demandé dans 42 s » (from Supabase's own message) or, past the hourly quota of the built-in SMTP, « Trop de liens demandés. Réessayez dans une heure. »
6. The link comes back with `?token_hash=…&type=email`. The page verifies it with `verifyOtp`, removes the parameters from the address bar (a `#cam=` hash is kept), restores the saved view once and deletes it, and shows « Connecté · vue restaurée ». A fragment left by the default template (`#access_token=…&refresh_token=…`) is accepted with `setSession`. An expired, already used or altered link shows « Lien expiré ou déjà utilisé » / « Lien invalide » with « Recevoir un nouveau lien » (the address is pre-filled). If another tab of the app is waiting on « Vérifiez vos e-mails », supabase-js tells it too, and it signs in.

### Sync model

Every track and photo carries a status: `local`, `pending_sync`, `synced`, `sync_error`.

| Event | Status |
| --- | --- |
| Import signed out, or offline | `local`, badge « Local » (dotted outline) |
| Import signed in and online | `pending_sync`, uploaded right after it is cached, then `synced` (no badge) |
| Upload fails | `sync_error`, badge « Échec de synchro » and « Réessayer » on the row, and in the panel |
| Back online (`online` event), sign-in or reload while signed in | pull, then every `pending_sync` **and** `sync_error` record is uploaded again |
| Edit a `local` record | stays `local` |
| Edit any other record | `pending_sync`, then uploaded |
| Sign out | `synced` copies deleted from IndexedDB, everything else becomes `local` |

- **After sign-in** the user's rows are pulled into IndexedDB as `synced`, so another computer's data appears (photo thumbnails are downloaded; an original is downloaded when its card opens, then cached). Then, if there are local imports, the panel shows « N imports locaux sur cet ordinateur » with « Plus tard » and « Synchroniser (N) ». « Plus tard » keeps the badges and hides the offer for 24 hours (`pyren3d.syncLater`); it returns on a later load.
- **Retry on reconnect.** When the browser fires `online` and a session is there, the page goes through the same path as a sign-in (loading supabase-js first if the page started offline): pull, then upload every `pending_sync` and `sync_error` record, the ones the server has as well as the ones it does not (a photo with no row yet is sent with its files). `local` imports are still only counted for the offer, never sent silently. « Réessayer » stays for a manual retry. Two pulls never overlap: one asked while another runs is played once after it.
- **The decisions are pure and tested.** `pyren3d-terrain/src/sync_plan.rs` (`plan_pull`, `plan_upload`) turns the browser records `(id, updated_at, status)` and the server rows `(id, updated_at)` into steps: take the server copy (as `synced`), mark synced, push (and whether the row exists), delete the local copy, keep. `src/sync.rs` only carries these steps out. Its unit tests run the same plan against an in-memory fake browser store and a fake server with an offline switch and per-record failures (local imports wait for the offer, pending and failed records are pushed on reconnect, remote-only rows arrive as synced, last write wins both ways, server deletions, a failed push retried on the next reconnect, sign-out).
- **Tracks** are upserted into `public.tracks` with `StoredTrack::to_supabase_row`. Each point keeps its GPX time: `StoredTrack::part_times` (same shape as `parts`, seconds since 1970-01-01 UTC, `None` without `<time>`; `serde(default)`, so older IndexedDB records load with an empty list and `STORED_TRACK_VERSION` is unchanged) goes to the `point_times jsonb` column added by `supabase/migrations/20261201020000_track_point_times.sql` (an array parallel to `geometry.coordinates`, `null` when the track has no times). That migration is applied by hand; until then PostgREST answers `PGRST204` for the unknown column and the client sends the same upsert again without `point_times` (`is_missing_point_times_column`, unit-tested), so sync keeps working. **Photos**: the original goes to `photos/<uid>/<photo-id>.<ext>`, the thumbnail to `photos/<uid>/<photo-id>_thumb.jpg` (the paths the write policies and check constraints expect), then the row is upserted into `public.photos`. A path outside `<uid>/` is refused before any write. Reads use a public SELECT policy (and a public bucket) so every visitor can list the rows and download the files.
- **Conflicts: last write wins on `updated_at`.** Pulling compares the browser copy with the server row: the larger `updated_at` wins; equal means the same version. A newer browser copy is kept and uploaded. A synced record gone from the server (deleted on another computer) leaves the browser; a record that is not `synced` is never removed by a pull. After a push the browser copy adopts the `updated_at` the server stamped (a trigger sets it on every write), so both sides compare equal. An edit made offline carries the browser's clock; with one user on two computers that is accepted. A photo's shooting time comes back from `timestamptz` in UTC on a computer that pulls it. The « Ignorer / Remplacer / Garder les deux » chooser is for the first import of a same file in US-14 and is not built here.
- **Changing or deleting a synced record needs the account.** Signed out, the UI refuses with « Connectez-vous pour modifier un élément déjà synchronisé ». Local records can always be edited and deleted offline. Deleting a record that may exist on the server needs a connection: the server copy is deleted first (row, then files), and a failure leaves the record in place. A delete made offline is therefore refused rather than queued.
- **Sign-out** (menu ⋯ of the account row) asks for a confirmation that says what stays: synced copies leave this browser, never-synced local imports stay. A failing network never keeps you signed in. Waiting for imports in flight, or « Annuler les imports et se déconnecter », is not built: an upload in flight at that moment ends harmlessly (its record is already `local` again, and the next sync upserts the same id).
- No Supabase Realtime. The service banner « L’espace en ligne ne répond pas… » appears (with « Réessayer ») whenever a request fails at the network level while signed in; the local copy stays usable.

### Supabase dashboard settings (to be set by hand, not by the code)

The exact settings (URL configuration and redirect URLs, Email provider with sign-ups closed, creating the user, the « Magic Link » template with `token_hash`, built-in SMTP limits, applying `20261201020000_track_point_times.sql`) are in **[docs/supabase-auth.md](docs/supabase-auth.md)**. The `tracks` migration and its owner-only RLS stay as they are. Photos were opened to family-wide reads by `supabase/migrations/20261204162000_photos_public_read.sql` (bucket `photos` is public; `SELECT` is allowed for `anon` and `authenticated`; writes stay owner-only).

### Screenshots: dev hooks

Always defined, inert until called; they touch neither the network nor `localStorage`, and never create a session or a JWT.

- `window.pyren3dOpenAuth()` opens the sign-in window.
- `window.pyren3dAuthState()` returns JSON: `auth` (`signed_out`, `signed_in`, `checking`), `debug`, `email`, `dialog`, `serviceDown`, `online`, `backendReady`, `syncing`, `lastSyncAgoS`, `localImports`, `viewSaved`.
- `window.pyren3dDebugAuth({...})` fakes a signed-in account **for screenshots**. Options: `email`; `sync`: `synced`, `local`, `pending`, `error` or `mixed` (the badges of every row); `agoS` (« Synchronisé il y a … », default 60 s); `offer: {photos, tracks}` (the « N imports locaux » offer); `serviceDown: true` (the banner); `dialog`: `form`, `sent` (42 s left), `expired`, `invalid`, `rate`, `hour`, `pause`, `failed` or `confirm`. `pyren3dDebugAuth(null)` clears everything. A fake account never pushes anything (`can_sync_now` is false) and « Se déconnecter » just clears it. `?debug=1` only logs a reminder in the console.
- `window.pyren3dImportGpxText(name, text)` (US-11) adds a track to have rows to look at.

```js
pyren3dOpenAuth()                                   // « Se connecter »
pyren3dDebugAuth({ dialog: 'sent' })                // « Vérifiez vos e-mails »
pyren3dDebugAuth({ email: 'antoine.moreaux@exemple.fr', sync: 'mixed', offer: { photos: 2, tracks: 1 } })
pyren3dDebugAuth({ email: 'antoine.moreaux@exemple.fr', serviceDown: true })
pyren3dDebugAuth(null)
```

### Deferred

Google Photos and the duplicate chooser (US-14), Coros (US-12b), queuing deletions made offline, waiting for in-flight uploads at sign-out, a tombstone-free multi-device delete while a copy is edited offline, name / avatar beyond initials (the account has only an e-mail), mobile (the panel is desktop only, like the rest of the Traces UI).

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
node --test crates/pyren3d-viewer/auth.test.mjs   # the JS bridge, against a fake supabase-js (no network)
npm run catalogue:verifier                          # US-38: the shipped catalogue against its schema and id registry
node --test crates/pyren3d-viewer/catalogue.test.mjs
```

The account logic (OTP flags, neutral « user not found », saved view lifetime, last write wins, storage paths, sign-out, status transitions, row mapping) is unit-tested in `pyren3d-terrain`; nothing in the tests calls the live project.

The GeoTIFF integration test runs only when `PYREN3D_DEM` points at the N42 E000 tile. CI does not download that tile.

```sh
PYREN3D_DEM=/path/to/Copernicus_DSM_COG_10_N42_00_E000_00_DEM.tif cargo test -p pyren3d-dem --lib
```

## Summits

Summit labels are drawn over this terrain. The official Spanish name comes first, with the UIAA altitude, and the local Aragonese or Catalan name underneath. The catalogue and the name overrides are in `data/ALTITUDES.md`. The marker sits on the heightfield (the highest sample within 45 m of the OSM point, plus 4 m), not at the official altitude. A ridge between the camera and that anchor ghosts a tier-A label and hides a tier-C one. Clicking a marker or its label dispatches `pyren3d-peak-selected` on `window`, updates `selectedPeak()`, and opens the summit card. The selected label turns orange (`#FF7A3D`, ink `#1A1206`) and the terrain draws an orange ring at the summit.

The card is the glass panel on the right. The title is the official Spanish name, with the local name underneath when it differs. The large figure is the UIAA altitude. The OSM `ele` sits under it. When the two altitudes differ, the row shows the gap in metres (`écart`). When they are equal, it reads `concordante avec UIAA`. Each figure names its source (the December 1995 UIAA bulletin, or the OpenStreetMap `ele` tag), and the OSM node links to openstreetmap.org. Escape (`KeyboardEvent.code`), the close button, or a click on empty terrain closes the card and leaves the camera where it is. Clicking another summit switches the card. Flight keys keep working while it is open. Personal photos within 500 m of the summit are listed in the card's photos slot (see « Personal photos »).

A glass search field at the top left (hidden on narrow viewports) matches `data/peaks.geojson` on the Spanish name and the local name, ignoring case and accents. A short list opens under the field; each row's second line ends with the horizontal distance and 8-point direction from the camera eye (`Tuca d'el Mich · 8,2 km S`, metres to the nearest 10 m under 1 km), kept current while the list is open. A query with no match shows « Aucun sommet ne correspond à « … ». Le catalogue compte 15 sommets. Essayez : Aneto, Maladeta, Mulleres. » and the view does not move. Choosing a match flies the camera to that summit and selects it, which opens the card. Escape clears the query, or leaves the field when it is already empty. Keys typed in the field do not fly the camera; `KeyboardEvent.code` flight keys are unchanged outside it.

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

With the account (US-13, see [Account and sync](#account-and-sync-us-13)) Supabase is the source of truth for tracks once signed in; IndexedDB stays the offline cache and keeps local imports until they are synced:

- `SupabaseTrackStore` in `store.rs`: the live Supabase adapter behind `TrackStore` (PostgREST `public.tracks`). It carries the project URL (`https://qhqeihwpukhviwmrvhll.supabase.co`) and the publishable key, both public by design (RLS does the protecting; no `service_role` key ever goes in the front end), and returns an error from every method without any network call. Its comments list the PostgREST calls US-13 will make.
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

**Storage.** IndexedDB database `pyren3d`, now version 2: object stores `photos` (the `StoredPhoto` JSON), `photo_thumbs` and `photo_files` (Blobs), keyed by the UUID and written in one transaction. The upgrade creates only the missing stores (`stores_to_create`, unit-tested for 1 → 2, fresh and repeated upgrades), so existing tracks survive. If another tab keeps the old version open the upgrade would wait for it: the page then falls back to memory storage with a notification instead of hanging. Imported signed out or offline, a photo is `local` with the « Local » badge; reloads read them back. `PhotoStore` (`photo_store.rs`) mirrors `TrackStore`: `IndexedDbPhotoStore`, `MemoryPhotoStore`, and the live `SupabasePhotoStore` (same public URL and publishable key constants; `public.photos` and the public `photos` bucket, wired by US-13, with family-wide reads added later).

`supabase/migrations/20261201010000_photos.sql` (to apply after the tracks migration; re-runnable): `public.photos` (owner defaulting to `auth.uid()`, `storage_path` / `thumb_path` constrained to start with `<owner>/`, `placement_source` in `exif` / `manual` / `google_photos`, `source` in `upload` / `google_photos`, `updated_at` trigger), RLS with owner-only insert / update / delete for `authenticated`. `20261204162000_photos_public_read.sql` then makes `SELECT` public (`anon` and `authenticated`) and turns the `photos` bucket public (25 MiB, JPEG / PNG / WebP); write policies on `storage.objects` stay limited to the folder `<uid>/`. `StoredPhoto::to_supabase_row(owner)` is the row; a unit test checks its keys against the migration. `taken_at` is sent with the recorded offset, or as UTC when the camera wrote none.

**Summit labels** now keep clear of every open panel: the left Traces · Photos panel or its pill, the search field, the right card (summit, track or photo), the placement banner, the mode pill and the ground HUD. Their rectangles are measured in the page each frame (`blocked_rects`); a label whose text box would touch one moves or becomes a dot, and a summit whose anchor is under one is not drawn (`LabelLayout::set_blocked`, unit-tested).

### Deferred

- **Linking a photo to a track by time (« Pendant : <trace> »).** Tracks now keep the time of each point (`StoredTrack::part_times`, US-13); the link itself is not built yet. Photos keep `taken_at` and its offset for it.
- From the designer's photo screens, not in the story scope: the viewing cone, « Aligner la vue » with the photo / relief fade, drag handles for direction, « Placer les n à la suite » and the suggestion to reuse a nearby photo's position.
- Sync (US-13) and Google Photos (US-14).

## Not in this pass

The heading tape and minimap of the designed HUD, and touch controls come later. For GPX tracks: parsing in a Web Worker, the dashed pass for hidden parts, direction chevrons, hover widening and the hover tooltip on the 3D track (with the matching profile cursor), duplicate detection, changing a track's colour, summits marked on the profile (the Supabase sync is US-13, see above).
