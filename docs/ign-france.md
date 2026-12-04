# IGN France orthophotos on the French side (US-17b)

PNOA (see [`pnoa.md`](pnoa.md)) has no photo north of the border: its tiles
show an olive placeholder there, which the PNOA detector turns into zero
coverage. On that side the terrain now takes the IGN France orthophotos
(BD ORTHO, « Photographies aériennes »). Like PNOA, the tiles are fetched **at
run time by the browser**; nothing is stored in the repository or the deploy.
The stylised relief shading still shows wherever neither service has a photo
(tile not loaded yet, failed, or outside both coverages).

Pure logic (URL, fetch filter, white-placeholder detection, border rule,
credit rule) is in `crates/pyren3d-terrain/src/ortho_fr.rs`, unit-tested
natively. The browser side is the same `crates/pyren3d-viewer/src/ortho_gpu.rs`
as PNOA (second request, staging, compositing). Shader, per-tile uniform and
bind groups are unchanged.

## Service

| | |
|---|---|
| Capabilities | `https://data.geopf.fr/wmts?SERVICE=WMTS&VERSION=1.0.0&REQUEST=GetCapabilities` |
| Encoding | KVP only |
| Layer | `ORTHOIMAGERY.ORTHOPHOTOS` (« Photographies aériennes ») |
| Style | `normal` (default) |
| Format | `image/jpeg` |
| Tile matrix set | `PM_0_19`: EPSG:3857 spherical Web Mercator (R = 6 378 137 m), levels 0–19, 256 × 256 px, top-left (−20 037 508.3427892, 20 037 508.3427892) |

Tile URL:

```
https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&LAYER=ORTHOIMAGERY.ORTHOPHOTOS&STYLE=normal&FORMAT=image/jpeg&TILEMATRIXSET=PM_0_19&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}
```

`PM_0_19` is the same grid as PNOA's `GoogleMapsCompatible`: the same
(z, col, row) is the same ground in both services (checked on tiles, and in
the test `french_tiles_cover_the_same_ground_as_pnoa`). The zoom chosen for
PNOA is used as is, so the cap stays z18 (z20 would be a 404 anyway).

CORS: `access-control-allow-origin: *` on 200 and on 404 (the OPTIONS preflight
answers 204). `cache-control: private, max-age=1814400` (21 days): the browser
cache serves revisits. Requests go without credentials, as for PNOA.

## What the service returns near the border

- Inside France: real imagery. In the terrain root it covers the whole French
  strip and a little of Spain, down to about 42.68° N.
- Outside France but inside its coverage: JPEG tiles of **pure white**
  (every pixel exactly 255, 255, 255), from z16 row 24160 (≈ 42.682° N)
  southward, with straight edges along the coverage polygon (horizontal, and
  vertical steps such as at z16 col 32863).
- Outside its coverage (south of about 42.618° N here): **HTTP 404** with an
  XML `ExceptionReport` « No data found ». That is "no French photo", not a
  failure.
- z11 and z12 have imagery everywhere (no white).

## White placeholder detection

Snow is the trap: on the French side the BD ORTHO has large snowfields
saturated to pure 255, up to 35 % of a z16 tile and 95 % of a z18 tile, in
connected groups as large as the placeholder's. Size alone cannot tell them
apart; the shape can. `detect_french_coverage`:

1. 4 × 4 px blocks whose 16 pixels are all exactly (255, 255, 255) are
   candidates.
2. A tile made only of candidates is the placeholder (coverage 0).
3. Otherwise a connected group of candidates is the placeholder when it
   touches the tile edge, holds at least 128 blocks (1/32 of a tile), and its
   frontier with the photo lies on **one straight line**: the RMS distance of
   its frontier blocks to their total-least-squares line is at most 1.25
   blocks. A coverage edge gives 0.5–0.9; snowfields, with ragged edges and
   rock islands, give 2.0 or more.
4. The mask grows by one block (JPEG ringing along the cut) and the coverage
   ramps over 16 px on the photo side, as for PNOA (shared code).

The rule is conservative on purpose. With the border rule below, a French pixel
only counts where PNOA has no photo, which is French ground, where IGN France
has real imagery: erasing snow there would show, whereas a missed piece of
white lies under PNOA photo and never shows.

On the probes (203 z16 tiles around the root, 48 z18 tiles in the snowfields,
10 coarse tiles z11–z15): every whole-white tile → 0; the straight cuts of row
24160 and the vertical strip of col 32863 → removed; **no snow tile flagged**.
Not flagged (all under PNOA photo, so invisible): a corner where a horizontal
and a vertical edge meet, and the notched coverage edges on z13–z15 tiles.
Known limit: a z17–z18 tile lying entirely inside a saturated snowfield
would read as all-white placeholder; none of the 48 z18 snow tiles sampled
did (95 % at most).

To rerun it on tiles dumped as raw 256 × 256 RGBA (`*.rgba`):

```sh
PYREN3D_IGN_SAMPLES=/path/to/dir cargo test -p pyren3d-terrain ign_probe_samples_report -- --ignored --nocapture
```

## Border rule

**PNOA wins wherever it has photo coverage; IGN France fills only what PNOA
lacks.** Per pixel, with the coverages in 0..1:

```
w_pnoa = cov_pnoa
w_fr   = cov_fr × (1 − cov_pnoa)
a      = w_pnoa + w_fr                      (≤ 1)
colour = (pnoa × w_pnoa + fr × w_fr) / max(a, ε)
```

Where neither has photo, `a = 0` and the relief shading shows, as before.
Why PNOA first: its placeholder detector already marks exactly the French
strip inside the root; the Spanish side and the overlap band (≈ 42.68–42.707°
N, where both have photo with different colour balance, IGN France darker and
bluer on the lakes) keep the PNOA look unchanged; the transition uses the
existing 16 px feather of the PNOA mask, so the seam is soft; the shading is
never applied twice.

The composite is made on the CPU when a tile is prepared for upload: one atlas
layer per WMTS key holds the composited RGBA, with the combined coverage in
alpha. Mipmaps stay coverage-weighted, so neither the olive nor the white
bleeds at a distance. Coarser ancestors drawn while a zoom loads are
composited the same way, so they show the French photo too.

## Fetching

- **Filter.** A key is asked of IGN France only when its northern edge is
  north of **42.66° N** (`needs_french`). PNOA has photo up to ≈ 42.707° N in
  the root and IGN France only white south of ≈ 42.682° N; 42.66° N leaves a
  margin below the overlap band. Coarse tiles straddling the border qualify.
  On the Spanish side no French request is made.
- **In parallel.** For such a key the PNOA and IGN France requests start
  together, sharing the existing limit of 6 in flight. A PNOA tile with no
  no-data at all is uploaded at once and the French request, useless, is
  aborted. A PNOA tile with no-data waits for the French answer (photo, white,
  or 404), at most **1.5 s**; the ancestor stays drawn meanwhile. If the French
  tile is later than that, or cannot come now (back-off, breaker), the PNOA
  tile is shown alone and recomposited when the French tile arrives, fading in
  over the ancestor like any new tile.
- **Abort.** French requests no longer wanted are aborted, like PNOA ones.
- **Health.** IGN France has its own `FetchHealth` (per-tile back-off 2 s,
  8 s, 30 s then 15 min; breaker after 8 failures in a row). A 404 counts as a
  success (no photo), so it never trips anything. Nothing on the French side
  feeds PNOA's health: a French outage leaves PNOA exactly as in US-17, and the
  French side shows the relief as before.
- **Memory.** Decoded halves waiting for their partner are kept on the CPU
  only while wanted or drawn, at most 64 tiles (16 MiB); tiles already shown
  alone go first.
- Nothing is fetched in « Relief ».

## Licence and credit

IGN open data, **Licence Ouverte / Open Licence Etalab 2.0** (capabilities:
Fees "none", AccessConstraints pointing to https://cartes.gouv.fr/cgu; the
BD ORTHO dataset on data.gouv.fr is « Licence Ouverte / Open Licence version
2.0 »). It asks for the source to be named. The credits add, next to the PNOA
one:

```
© IGN – Photographies aériennes
```

(`#credit-ign-fr`, `lang="fr"`). It shows only while a French photo
contributes to the image: habillage share > 0 and at least one visible tile
whose composite takes some pixel (≥ 1/255) from IGN France
(`french_credit_visible`). The PNOA credit keeps its own rule and now counts
PNOA pixels only.

## Dev hook

`window.pyren3dOrthoInfo()` keeps its keys and adds `frenchLoaded` (images
received), `frenchNoData` (404s and all-white tiles), `frenchPending`,
`frenchFailed`, `frenchGivenUp`, `frenchPaused`, `frenchAborted`,
`frenchStaged`, `frenchSlots` (layers with French pixels), `frenchOnScreen`
and `frenchLastError`.
