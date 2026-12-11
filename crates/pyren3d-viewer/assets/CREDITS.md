# Asset credits

| File | Source | Author | Licence |
| --- | --- | --- | --- |
| `runner.glb` | « Universal Animation Library » (Standard), `Unreal-Godot/UAL1_Standard.glb`, trimmed by `tools/build_runner_glb.mjs`, which also adds a cap and bakes the trail outfit's vertex colours (authored in the script, no other asset) — <https://quaternius.itch.io/universal-animation-library>, <https://quaternius.com/packs/universalanimationlibrary.html> | Quaternius | CC0 1.0 (<https://creativecommons.org/publicdomain/zero/1.0/>) |
| `trails.geojson`, `osm-areas.geojson`, `discover-places.geojson` (built by `tools/extract_discover_places.py`), `water-points.geojson` (US-29, built by `tools/extract_water_points.py`) | OpenStreetMap | © les contributeurs OpenStreetMap | ODbL 1.0 |
| Weather (US-30): live forecast (`api.open-meteo.com`, fetched by the browser) and the five scenarios of `crates/pyren3d-terrain/src/weather/scenario.rs` (hourly rows of the Historical Weather API, `archive-api.open-meteo.com`, fetched once on 11 Dec. 2026) | Open-Meteo — <https://open-meteo.com/> | Open-Meteo.com | CC BY 4.0 (<https://creativecommons.org/licenses/by/4.0/>), free non-commercial tier (choice 6.9 A) |

CC0 needs no attribution; the runner is credited anyway (US-22, decision 28):
in the Trail dock (« Coureur : Quaternius (CC0) »), in `docs/trail.md` and in
the README.

Open-Meteo requires attribution wherever a value shows (US-30): « Données
météo : Open-Meteo.com (CC BY 4.0) », linked, in the Météo block of
Habillage, under the Réaliste weather pill and in the credits line.
