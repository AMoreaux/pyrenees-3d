# Altitudes and names

The 15 summits of the Maladeta catalogue take their displayed altitude from the
UIAA list of the 3 000 m Pyrenees, zone 9 (Maladeta), published in 1995 and
reproduced at <https://www.theuiaa.org/3000-pyrenees/>. Where that figure and
OpenStreetMap `ele` disagree, the UIAA altitude wins. Every other
`natural=peak` in the bbox keeps the OSM `ele`.

The marker is not drawn at that official altitude. Copernicus GLO-30 rounds
the sharp summits off (Aneto is about 3 363 m on the heightfield, 3 404 m
UIAA), so the anchor is the highest post within 45 m of the OSM coordinate,
plus 4 m. The text still shows the UIAA figure.

Spanish names are the official ones from the product brief (`name:es`, or the
brief's Spanish form when OSM has none). The second line is the local
Aragonese or Catalan name. A few of those are explicit, because a generic
`name:an` / `name:ca` rule does not match the names the labels should show:

| OSM id | Spanish | Local | Why the local line is not the raw tag |
| --- | --- | --- | --- |
| 4252339778 | Pico Aneto | Tuca d'Aneto | `name:an` is `Tuca d'Aneto / Pic d'Aneto`; the first part is the local line |
| 255545541 | Pico Maldito | — | `name:ca` is `Pic Maleïto`, which is not shown |
| 1250020531 | Pico del Medio | Tuca d'el Mich | catalogue form |
| 255545933 | Tuc de Mulleres | Tuc de Molières | local line is `name:ca`, not `name:an` |
| 1250040083 | Tuca de Vallibierna | Roca Bllanca | the second part of the slash-separated local name |
| 3429961790 | Tuca de Culebras | Tuca de Culebres | OSM has no `name:es`; Spanish is the brief's name, local is the OSM `name` |

Other peaks use `name:es` (else `name`) and, underneath, the first
slash-separated part of `name:an`, else `name:ca`, else `name`, when it
differs from the Spanish line.

## Catalogue

| OSM id | Spanish | Local | UIAA m | OSM ele m | Tier |
| --- | --- | --- | --- | ---: | ---: |
| 4252339778 | Pico Aneto | Tuca d'Aneto | 3404 | 3404 | A |
| 1250020206 | Punta de Astorg | Punta d'Astorg | 3355 | 3354 | B |
| 255545541 | Pico Maldito | — | 3350 | 3354 | B |
| 5003473125 | Espalda de Aneto | Esquena de l'Aneto | 3350 | 3345 | B |
| 1250020531 | Pico del Medio | Tuca d'el Mich | 3346 | 3349 | B |
| 623866300 | Pico de la Maladeta | Tuca de la Maladeta | 3308 | 3312 | A |
| 623866271 | Pico de Coronas | Tuca de Corones | 3293 | 3297 | B |
| 255545807 | Pico de Tempestades | Tuca de Tempestats | 3290 | 3289 | B |
| 255545818 | Margalida | Tuca d'el Cabo de Barrancs | 3241 | 3251 | C |
| 626949753 | Pico de Russell | Tuca d'el Cap de la Vall | 3205 | 3205 | C |
| 3208807850 | Diente de Alba | Dien d'Alba | 3136 | 3121 | C |
| 2411007271 | Pico del Alba | Tuca d'Alba | 3118 | 3112 | C |
| 1250040083 | Tuca de Vallibierna | Roca Bllanca | 3067 | 3059 | C |
| 3429961790 | Tuca de Culebras | Tuca de Culebres | 3062 | 3053 | C |
| 255545933 | Tuc de Mulleres | Tuc de Molières | 3010 | 3010.1 | C |

Tier A is Aneto and Maladeta, labelled at any distance. Tier B is the rest of
the catalogue at or above 3 250 m UIAA (label within 9 km, a dot until 18 km).
Tier C is the rest of the catalogue (label within 5 km, a dot until 10 km).
Margalida is 3 241 m UIAA, so it is tier C. Everything else in the Overpass
extract is tier D: a dot within 2 km, a name only while hovered or selected.

The Overpass snapshot is `data/sources/overpass-natural-peak-2026-12-01.json`
(`natural=peak` inside 42.57–42.71° N, 0.50–0.73° E). `data/peaks.geojson` is
produced from it and compiled into the viewer, so a deploy does not regenerate it:

```text
pyren3d-dem peaks --overpass data/sources/overpass-natural-peak-2026-12-01.json --output data/peaks.geojson
```

The heightfield is the same u16 decimetre quadtree the viewer already flies,
written by `pyren3d-dem tile` from the Copernicus GLO-30 tile
`Copernicus_DSM_COG_10_N42_00_E000_00_DEM` into `data/tiles/maladeta` (EGM2008
metres, gitignored). The anchor search and the ridge ray both sample that
tree. `data/` is gitignored on purpose; this note, the GeoJSON, and the
Overpass snapshot are tracked so the catalogue stays with the source.
