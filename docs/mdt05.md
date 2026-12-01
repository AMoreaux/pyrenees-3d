# MDT05, the fine terrain of the « Détail du relief » (US-15)

Levels 5 and 6 of the Maladeta quadtree come from the IGN / CNIG **MDT05**
(Modelo Digital del Terreno, 5 m, 1.ª cobertura PNOA-LiDAR). Levels 0 to 4 stay
the Copernicus GLO-30 base. This file records where the data comes from, what
was decided about heights, and how to rebuild it.

## Source

| | |
| --- | --- |
| Product | MDT05, 1.ª cobertura PNOA-LiDAR, 5 m |
| Served by | public INSPIRE WCS 2.0.1, `https://servicios.idee.es/wcs-inspire/mdt` |
| Coverage | `CoverageId=Elevacion4258_5`, `format=image/tiff` |
| Capabilities | `https://servicios.idee.es/wcs-inspire/mdt?request=GetCapabilities&service=WCS&version=2.0.1` |
| Raster | signed 16-bit integer metres, tagged EPSG:4326 (the coverage name says ETRS89 / 4258; horizontally the two agree to centimetres and no shift is applied) |
| Grid | 1/22 200° (4.5045…e-05°, 5.00 m of latitude at 111 km/°). `wcs-plan` snaps subsets to this grid so strips share pixel edges |
| MTN50 sheets | 180 « Benasque » (32-09), E 0°28′45″–0°48′45″ / N 42°30′–42°40′; 148 « Vielha » (32-08), same longitudes, N 42°40′–42°50′ (the fringe north of 42.667°) |
| Official sheet files | `PNOA_MDT05_ETRS89_HU31_0180_LID.TIF` and `…_0148_LID.TIF` at <https://centrodedescargas.cnig.es/CentroDescargas/modelo-digital-terreno-mdt05-primera-cobertura>. They are UTM 31N, which the CLI refuses (it reads geographic rasters). The WCS was used instead because it needs no account |
| Licence | Orden FOM/2807/2015, IGN data policy (<https://www.ign.es/web/ign/portal/politica-datos>): compatible with CC-BY 4.0, attribution required, « Obra derivada de » for a derived work |
| Credit shown | `Obra derivada de MDT05 (1.ª cobertura PNOA-LiDAR) © Instituto Geográfico Nacional / CNIG.` |

The WCS refuses a raster wider or taller than 4096 px. The box 0.50–0.73° E,
42.57–42.71° N is 5 106 × 3 108 px, so it is fetched in two longitude strips
that overlap by 0.005° (111 columns). Subset edges are snapped to the native
grid (an odd overlap is split 55 / 56 px, never on a half-pixel); otherwise
the service stretches each strip and they will not join. The overlap is
pixel-identical (largest difference 0 m), and the CLI joins the strips in
memory. The planning is `pyren3d-dem wcs-plan`; the download is
`scripts/fetch-mdt05.sh`.

## Rebuild

```sh
cargo run -p pyren3d-dem --release -- tile        # GLO-30, levels 0 to 4 (as before)
scripts/fetch-mdt05.sh --tile                     # fetch the strips, then add levels 5 and 6
```

Or, with files already on disk (one mosaic, or the strips; integer or float):

```sh
cargo run -p pyren3d-dem --release -- detail --mdt05 mdt05-maladeta.tif
cargo run -p pyren3d-dem --release -- detail --mdt05 west.tif --mdt05 east.tif
```

`detail` never rewrites levels 0 to 4. It deletes any previous level 5 and up,
writes the new ones, and updates `index.json` (`max_level`, the elevation
range, and a `detail` block: source, coverage id, licence, sheets, vertical
datum note, raster extent, blend width, and the tiles that exist per level).
Running `pyren3d-dem tile` again rebuilds the base and **deletes** levels 5
and 6; run `detail` after it.

## Layout and size

Root 18 863.54 m, 65 × 65 samples, 8 450 bytes per tile, `u16` decimetres,
65535 = nodata. Level 5 posts every 9.21 m, level 6 every 4.61 m, which is
MDT05's own grid.

| Level | Tiles written | Of a full square |
| --- | --- | --- |
| 5 | 896 (x 0–31, y 2–29) | 1 024 |
| 6 | 3 584 (x 0–63, y 4–59) | 4 096 |
| Total | 4 480 tiles, 37 856 000 bytes (36.1 MiB) | 5 120 tiles, 43 264 000 bytes |

The box is wider than it is tall relative to its square root tile, so the
rows outside it are not written. Every written level-5 tile has its four
level-6 children, and every level-4 tile touching the box has its four level-5
children, so the viewer can split a tile without leaving a hole. Tiles are
static files `tiles/{level}/{x}/{y}.u16`, not part of `tiles.bin`.

## Vertical datum: no offset applied

- GLO-30 (levels 0 to 4): orthometric heights on **EGM2008**.
- MDT05 (levels 5 and 6): IGN calls them « alturas ortométricas »; the Spanish
  official vertical datum is **REDNAP** (mean sea level at Alicante). The
  product pages read for this work do not name a geoid model inside the WCS
  payload, so none is claimed here.

MDT05 minus GLO-30 was measured over the box (GLO-30 sampled bilinearly,
25 296 points every 25 MDT05 pixels, `datum-stats.json` of the preparation):

| Sample | n | mean | median | std |
| --- | --- | --- | --- | --- |
| all | 25 296 | +0.07 m | +0.44 m | 9.6 m |
| gentle 3 × 3 patches (range < 15 m) | 23 648 | −0.19 m | +0.41 m | 8.0 m |

By altitude: valleys below 1800 m, mean −6.0 m; 1800–2500 m, +0.2 m; above
2500 m, +3.7 m. The scatter of several metres and its slope-dependent pattern
are what a 30 m grid against a 5 m one gives (a ridge is lower on the coarse
grid, a valley floor higher). It is not a stable geoid offset of a few
decimetres, so **no constant offset is applied**.

## Where the two meet

- **Edge of the MDT05 raster.** Inside the raster, within 50 m (`--feather-m`)
  of its edge, each post is the MDT05 height pulled toward the GLO-30 parent
  (the level-4 tile at that position) with a smoothstep weight: exactly the
  parent at the edge, exactly MDT05 from 50 m inward. Outside the raster, and
  wherever MDT05 has no value, the post is the parent height. Nothing is added.
  The same function of position gives the same value on both sides of a tile
  edge, so tiles of one level still share their edge posts.
- **Between levels while flying.** A level-5 or 6 tile next to a coarser tile
  differs by the few metres above. The viewer's vertical skirts close the gap
  as for any level change; the heights are not blended there.
