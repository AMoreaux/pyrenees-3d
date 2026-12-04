# PNOA orthophotos on the terrain (US-17)

The relief is draped with the IGN Spain PNOA orthophotos. The tiles are fetched
**at run time by the browser** from the official WMTS: nothing is pre-baked,
nothing is stored in the repository or in the Vercel deploy. Where there is no
photo (the service fails or a tile is not loaded yet), the stylised relief
shading stays, with no holes and soft seams. On the French side, outside PNOA,
the IGN France orthophotos fill the gap (US-17b, [`ign-france.md`](ign-france.md));
the relief shows there only when neither service has a photo.

Pure logic (Web Mercator, tile choice, the no-data detector, the slot cache,
retries, « Habillage ») is in `crates/pyren3d-terrain/src/ortho.rs` and is
unit-tested natively. The browser side is `crates/pyren3d-viewer/src/ortho_gpu.rs`
(fetch, texture array, bind groups), `ortho.rs` (the control, `localStorage`,
the credit, the hooks), `app_ortho.rs` (per-frame hook) and `shader.wgsl`
(`ortho_photo` in `fs_terrain`).

## Service

| | |
| --- | --- |
| Capabilities | `https://www.ign.es/wmts/pnoa-ma?SERVICE=WMTS&REQUEST=GetCapabilities&VERSION=1.0.0` |
| Encoding | KVP only (the RESTful paths answer 400) |
| Layer | `OI.OrthoimageCoverage` « Imágenes de satélite Sentinel y ortofotos PNOA »: Sentinel-2 at scales smaller than 1:70 000, PNOA orthophotos above |
| Style / format | `default`, `image/jpeg` (PNG also exists; JPEG is used) |
| Tile matrix set | `GoogleMapsCompatible` (EPSG:3857, spherical Web Mercator, R = 6 378 137 m), levels 0–20, 256 × 256 px, top-left corner (−20 037 508.342789244, 20 037 508.342789244); `TILECOL` grows east, `TILEROW` grows south |
| CORS | `access-control-allow-origin: *`, `cache-control: public, max-age=31536000` |
| Licence | CC BY 4.0 scne.es (Orden FOM/2807/2015); fees: none |

Tile URL:

```
https://www.ign.es/wmts/pnoa-ma?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&LAYER=OI.OrthoimageCoverage&STYLE=default&FORMAT=image/jpeg&TILEMATRIXSET=GoogleMapsCompatible&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}
```

Check values (unit-tested): Aneto (0.6567° E, 42.6311° N) is z16 (32887, 24172),
z17 (65775, 48345), z18 (131550, 96690); Port de Vénasque (0.6355° E,
42.7045° N) is z16 (32883, 24154). Ground resolution at 42.64° N: z14 ≈ 7.0 m/px,
z15 ≈ 3.5, z16 ≈ 1.76, z17 ≈ 0.88, z18 ≈ 0.44.

## Attribution

While a photo contributes to the image (habillage above 0 and at least one
loaded photo tile on a visible terrain tile), the credits show, in Spanish
(`lang="es"`):

> PNOA cedido por © Instituto Geográfico Nacional de España

It is the official PNOA visualisation wording. It is hidden in « Relief » or
when no photo is on screen, like the MDT05 credit. The MDT05 formula
« Obra derivada de » is not used: no derived raster is produced, the tiles are
shown as served.

## Mapping onto the terrain

The terrain frame is East-Up-North (X east, Y up, Z north) on the
equirectangular `LocalProjection` centred 0.615° E 42.64° N. Every drawn
terrain tile gets its own group-1 bind group: a uniform and the shared texture
array. The uniform maps the world position to a pixel of the tile's WMTS grid:

- x: `ref.x + dx · sx` (Mercator x is linear in longitude);
- y: `ref.y + dz · (c1 + dz · (c2 + dz · c3))`, the cubic Taylor expansion of
  the Mercator ordinate around the tile's south-west corner.

The constants are computed in f64 on the CPU from a per-tile reference, so f32
only ever sees deltas of a few kilometres: the shader matches the f64 Mercator
to better than 0.1 px at z18 (tested). Sampling uses the gradients of the
continuous grid position (`textureSampleGrad`), so cell borders have no mip
seam.

## Zoom selection

For each drawn terrain tile:

1. Target ground size = min(mesh spacing of the tile, one screen pixel at the
   distance from the camera to the tile's box). Screen pixel =
   `distance · 2 · tan(fov/2) / viewport height px`.
2. Continuous zoom = the zoom whose ground resolution at 42.64° N equals the
   target; integer zoom = its ceiling, clamped to **9 … 18** (never above z18,
   ≈ 0.44 m/px).
3. Hysteresis: a tile keeps its zoom while the continuous zoom stays within
   0.35 of the band that zoom owns.
4. Grid cap: the WMTS tiles covering the terrain tile (with a one-texel margin)
   must fit **6 × 6**; otherwise the zoom drops until they do.
5. Budget: if the visible tiles want more WMTS tiles than 70 % of the cache,
   every zoom is lowered one step at a time (`bias`), so the rest of the cache
   keeps what is shown while new tiles load.
6. Fetch order: nearest visible terrain tile first. Tiles outside the frustum
   keep what they have but fetch nothing. Nothing is fetched in « Relief ».

While a cell's own tile is not loaded, the nearest loaded ancestor (up to 5
zooms coarser) is drawn instead, so a zoom-in shows a coarser photo rather than
flashing the relief. On a zoom-out the finer grid stays until the coarser one
is complete. A newly arrived tile fades in over 300 ms over what was there.

## No-data detection (French side)

North of the border (around 42.709° N near 0.615° E) the high-zoom PNOA tiles
show a placeholder: large rectangles of near-constant olive or khaki, sometimes
with a thick black border line. Each decoded tile is checked before upload and
its photo coverage is written into the alpha channel:

1. 4 × 4 px blocks that are flat (mean channel std < 2) and olive
   (20 ≤ G − B ≤ 60, mean < 175) are candidates.
2. Only large connected groups are no data: at least 64 blocks (32 when the
   group touches the tile edge), with a mean std under 1.1. Real meadows,
   lakes and scree make small or less flat groups and stay photo.
3. The mask is dilated by one block, small enclosed photo islands (< 256
   blocks) are filled, and the black border line next to it (blocks ≥ 25 %
   near-black) is added.
4. Coverage ramps from 0 to 1 over 16 px away from the mask.

That coverage is also where the IGN France photo of the same tile is
composited in (PNOA wins where it has photo; see [`ign-france.md`](ign-france.md)).

Mipmaps are built on the CPU with coverage-weighted colours, so the olive never
bleeds into the photo at a distance. On the probe tiles (`probe_samples_report`,
ignored test, see the test's doc comment): 94 Spanish tiles, 0 % flagged; 14
tiles north of 42.73° N, 10 flagged (70 % of their pixels), the four kept being
real imagery of the Val d'Aran.

To rerun it, dump 256 × 256 tiles as raw RGBA (`*.rgba`) into `fr/` and `es/`
under one directory, then:

```sh
PYREN3D_ORTHO_SAMPLES=/path/to/dir cargo test -p pyren3d-terrain probe_samples_report -- --ignored --nocapture
```

## Cache and network limits

- One `Rgba8Unorm` texture array of 256 px layers with full mip chains (about
  341 KiB per layer). Each layer is a whole texture: with clamp-to-edge and
  linear filtering nothing bleeds between tiles, so no gutter is needed.
- Byte budget 64 MiB (191 layers) on desktop GPUs, 32 MiB (95 layers) on
  integrated or software renderers and narrow screens; at most 256 entries and
  never more than the device's array-layer limit.
- Least-recently-used eviction; a layer drawn this frame (or wanted, or a
  fallback ancestor of a drawn cell) is pinned and never evicted.
- At most 6 requests in flight (`fetch` with `AbortController`, CORS, no
  credentials); requests no longer wanted are aborted. At most 4 uploads per
  frame.
- Failures retry after 2 s, 8 s and 30 s, then the tile is left to the relief
  for 15 min. Eight failures in a row pause every fetch for 60 s, so a dead
  WMTS costs a bounded number of requests and the site stays usable.

## « Habillage »

A glass panel at the bottom right, just above « Détail du relief », same
width (236 px), desktop only (hidden under 760 px):

- title « Habillage », segmented « Photo » / « Mélange » / « Relief », and for
  « Mélange » only a 0–100 % slider (share of the photo);
- **default: Photo**;
- the choice is kept in `localStorage` under `pyren3d.habillage`
  (`photo`, `relief`, or `mix:NN`);
- changing it never reloads tiles: only the photo weight in the shader moves,
  animated over 200 ms;
- no keyboard shortcut (arrows inside the control move between modes).

In the shader `k = habillage × coverage × fade-in`; the lit relief is mixed
toward the photo (with a light hillshade relative to flat ground so the shape
stays readable), then the selection ring and the existing fog apply.

Summit labels get a 4 px `#0B1018` halo over the photo (`#labels.is-ortho`,
from 25 % photo with a photo on screen) and keep the 3 px halo over the relief;
hover and selected labels still drop it. Leader lines get a thin dark edge.

Dev hooks:

- `window.pyren3dSetHabillage(mode, mix?)`: `"photo"`, `"relief"`, `"mix"`
  (optional share 0–100) or `"mix:NN"`; returns `false` for an unknown mode;
  remembered like a click.
- `window.pyren3dHabillage()`: the stored value, e.g. `"photo"` or `"mix:40"`.
- `window.pyren3dOrthoInfo()`: JSON counters (`loaded`, `pending`, `failed`,
  `givenUp`, `paused`, `aborted`, `evictions`, `atlasBytes`, `capacity`,
  `wanted`, `bias`, `noDataTiles`, `photoOnScreen`, `factor`, `zooms` histogram
  of the drawn grids, `lastError`…), refreshed every 15 frames.
