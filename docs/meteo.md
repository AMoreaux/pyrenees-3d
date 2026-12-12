# Météo (US-30)

A credible weather in the scene, and the quantities (temperature, wind,
humidity, precipitation, snow) that US-29 (hydration) and US-31 (clothing)
will read. On its own the weather never changes the metabolic power Ḗ.

Code: `crates/pyren3d-terrain/src/weather/` (pure, tested natively) and, in
the viewer, `weather.rs` (page, fetch, storage, hooks), `app_weather.rs`
(frame loop), `precip_gpu.rs` / `precip.wgsl` (particles).

## Source and credit

- Open-Meteo, data under CC BY 4.0, free tier for non-commercial use
  (choice 6.9 A: the site has no subscription and no advertising). Limits
  read on 5 Dec. 2026: 600 calls/min, 5 000/h, 10 000/day, 300 000/month.
- « Données météo : Open-Meteo.com (CC BY 4.0) », linked, wherever a value
  shows: the Météo block of Habillage, under the Réaliste pill, and in the
  credits line while weather values are in use. Also in
  `crates/pyren3d-viewer/assets/CREDITS.md`.

## Request, cache, throttle

- Request (browser `fetch`, no key, `credentials: omit`):
  `https://api.open-meteo.com/v1/forecast?latitude=<cell centre>&longitude=<…>`
  `&current=temperature_2m,relative_humidity_2m,precipitation,rain,snowfall,weather_code,cloud_cover,wind_speed_10m,wind_direction_10m,wind_gusts_10m`
  `&hourly=temperature_2m,relative_humidity_2m,precipitation,rain,snowfall,weather_code,cloud_cover,wind_speed_10m,wind_direction_10m,wind_gusts_10m,visibility,freezing_level_height`
  `&past_hours=12&forecast_hours=48&timezone=GMT&wind_speed_unit=kmh&timeformat=unixtime`
  (US-35: 12 past hours and 48 h of forecast, every hourly row kept in the
  cache entry; was `past_hours=3&forecast_hours=12`). Still a direct client
  call: the page's Edge function is not built (no key, same 1 h cache).
  Open-Meteo answers with `access-control-allow-origin: *` (checked with curl).
- Cell: 0.1° × 0.1° (≈ 11 × 8 km here, 3 × 3 cells over the extract); the
  models behind Open-Meteo are 1–11 km, a finer cell would only fetch the same
  values more often.
- No `elevation` parameter: Open-Meteo downscales to its 90 m DEM at the cell
  centre and returns that `elevation`; we correct from there to the reference
  altitude with the page's gradient. One cached answer then serves every
  altitude of the cell, and live data and scenarios follow the same rule.
- Reference point: the runner in the Trail, the walker on foot, else the
  ground at the centre of the view (looked up every 0.5 s).
- Cache: `localStorage` `pyren3d.meteo.cache.v1`, one entry per cell (12 at
  most), valid 1 h, the same for visitors and accounts. Nothing goes through
  Supabase; nothing is broadcast to other players (US-24).
- Throttle: a cell is fetched only after the reference point has stayed in it
  1.5 s, and only when its cache is missing or older than 1 h; one request at
  a time; at most 6 started per rolling minute; 8 s timeout (`AbortController`);
  after a failure the cell waits 5, 10, 20, then 60 min. Never per frame.
- Offline or failing: this cell's last cache (marked « Dernières données, il y
  a … »), else another cell's, else « Beau froid » with « Météo indisponible :
  scénario Beau froid ». While the very first answer is awaited the scene stays
  neutral.

**Edge Function (page design, not deployed).** The page asks for an Edge
Function with a server-side cache. This story calls Open-Meteo from the
browser instead (no deployment possible here). An Edge Function would slot in
behind the same request: replace `FORECAST_ENDPOINT` in
`weather/openmeteo.rs` by the function URL; it would forward the same query
and return the same JSON, and the client cache and throttle stay as they are.

## Scenarios (real hours)

Hourly rows of the Open-Meteo Historical Weather API (reanalysis) for the cell
42.636 N 0.664 E (Maladeta – Aneto, elevation 2 810 m), fetched once on 11 Dec.
2026 (`archive-api.open-meteo.com/v1/archive?latitude=42.65&longitude=0.65&start_date=2022-01-01&end_date=2023-12-31&hourly=…`).
Daytime hours meeting each criterion:

| Scenario | Hour (Madrid) | T | HR | Precip. | Cloud | Wind (gusts) | Code |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Beau froid (also the fallback) | 24 janv. 2022, 13 h | −5.9 °C | 41 % | 0 | 0 % | 8.0 km/h S (36.4) | 0 |
| Chaud (warmest dry hour) | 23 août 2023, 13 h | 20.5 °C | 23 % | 0 | 12 % | 4.5 km/h NE (22.3) | 0 |
| Vent fort (windiest dry hour) | 1er févr. 2022, 11 h | −10.8 °C | 80 % | 0 | 69 % | 24.4 km/h N (125.6) | 2 |
| Pluie | 25 août 2022, 15 h | 8.5 °C | 87 % | 4.4 mm rain | 100 % | 9.5 km/h NE (40.7) | 63 |
| Neige | 23 févr. 2023, 12 h | −5.9 °C | 96 % | 4.0 mm, 2.8 cm snow | 100 % | 10.3 km/h S (73.4) | 75 |

Reanalysis winds are smooth in high relief: 24 km/h is the strongest dry
daytime mean over the two years (gusts are much stronger).

## Model (constants in `weather/meteo.v1.json`)

- Temperature: `T(z) = T_cell − 6.5 × (z − z_cell) / 1000` (ICAO Doc 7488 / ISO
  2533). Valley inversions are not modelled; humidity and the 10 m wind hold at
  every altitude (hypothesis).
- « Ressenti »: JAG/TI 2001 wind chill `13.12 + 0.6215 T − 11.37 V^0.16 + 0.3965 T V^0.16`,
  shown for T ≤ 10 °C and V ≥ 4.8 km/h; an indicator only.
- Grip (page hypothesis): wet ground → +0.05 on `rock` and `scree`; fresh snow
  above the 0 °C isotherm → the surface counts as `snow` (a glacier stays a
  glacier). Wet or snowy when ≥ 0.2 mm fell over the last 3 hours (current
  one included); snow when T(z) ≤ 0 °C, or when the cell reports snowfall and z
  is at or above the cell (hypothesis). Applied per frame at the runner's
  altitude in the Réaliste, and per 25 m segment in the Découvrir estimate.
- Thermoregulation: apparent temperature (Steadman 1994, Bureau of Meteorology
  form) `AT = T + 0.33 e − 0.70 v − 4.00`; the US-25 drift is multiplied by 1
  up to AT 15 °C, linearly to × 2 at 30 °C, at most × 3 (hypothesis; direction
  supported by González-Alonso et al. 1999, Galloway and Maughan 1997, Ely et
  al. 2007). The drift acts on the displayed HR only: in HR-zone control the
  runner slows down. Wind enters only here (convective cooling), never as an
  aerodynamic cost (Pugh 1971 out of scope in v1). Cold has no effect (US-31).
- Ḗ, speed at a given effort and glycogen use never depend on the weather.
  Neutral conditions give exactly the US-25 / US-26 / US-27 results.

## Scene

- Cloud cover: the direct sun × (1 − c^1.5); the total light on flat ground
  follows Kasten and Czeplak 1980 (`1 − 0.75 c^3.4`), −30 % more at 4 mm/h of
  rain and over; the sky light fills in grey; sky, horizon and haze turn grey;
  the sun disc fades; no shadow map under a full overcast. The sun's position
  is unchanged (the hour stays master).
- Haze: the height-fog density × (1 + 0.6 c² + rain/snow/fog terms).
- Particles: one instanced draw of camera-facing quads in a box around the
  camera (rain 6 000 streaks at most, snow 4 000 flakes), falling and drifting
  with the wind, phase from T at the reference altitude, fading out from 300 to
  1 500 m above ground.
- Wind: the crowns' sway × (1 + (V − 10 km/h) / 8), at most × 4, and a lean
  downwind with gusts; unchanged up to 10 km/h; off from the vegetation
  regulator's tier 2.
- Clear, dry and calm weather leaves the scene exactly as before.
- Budget: proposed reserve 0.5 ms GPU; only measured under SwiftShader here,
  the cost on a real GPU (Iris Xe protocol of US-21) is not measured.

## Extension points

- US-28: the Sac's forecast banner reads `Meteo::forecast(cell)` (12 hours) and
  shows `ui::CREDIT_TEXT`.
- US-29: sweat factor g_T from `Conditions::t_c` / `rh_pct` (or
  `apparent_c`); the fluid-balance drift multiplies in `physio_modifiers`.
- US-31 (done, [`vetements.md`](vetements.md)): IREQ inputs
  `Conditions::t_c`, `rh_pct`, `wind_mps` (10 m, × 2/3 at body height) and
  `precip_mm_h` (wetting of a non-waterproof layer) via
  `thermique::ThermalWeather::of`; the cold effect is
  `Modifiers::souffle_refill_scale`, set by `Realiste::mods_now` on top of
  `physio_modifiers` (which stays unchanged). The Sac's isolation bar reads
  the forecast hours at the banner's altitude (most demanding hour).

## Hooks

- `window.pyren3dMeteoInfo()`: JSON — mode, scenario, source
  (`live` / `cached` / `scenario` / `fallback` / `loading`) and age, errors and
  request counters, cell, reference point, raw cell values, conditions at the
  reference altitude (T, ressenti, apparent T, wind, label, wet, fresh snow,
  drift scale), render parameters, the Réaliste's grip and drift, the pill,
  the credit.
- `window.pyren3dMeteoSet({ mode: 'live' })`, `({ scenario: 'pluie' })`,
  `({ offline: true })`, `({ inject: <Open-Meteo answer> })` (a fresh live
  answer for the current cell, for tests without network),
  `({ clearCache: true })`.

## Météo évolutive en cours de sortie (US-35)

During a run (Trail Réaliste by hand, autoplay ×1 … ×50, ghost) the weather
evolves hour by hour instead of staying the start's. Code:
`weather/series.rs` (series, interpolation, soil humidity, trend, storm),
`weather/scenario_series.rs` + `scenarios-meteo.v2.json` (scenario series),
`weather/band.rs` (the Sac's hourly band), `sortie/meteo.rs` (the run's
state, « Météo rencontrée », the ghost's line), the step in `sortie/sim.rs`;
viewer `app_weather.rs`, `app_band.rs`, `app_sortie.rs`, `shader.wgsl`,
`precip.wgsl`. Every threshold is a named hypothesis of `meteo.v1.json`
(`evolution`, `notes.evolution`, `notes.visibilite`), Koschmieder's 3,912
is published (`notes.koschmieder`). No new physiological constant.

### Series, frozen at the start (decision PO 35.1 A)

- « Du jour »: the cached Open-Meteo answers (12 past + 48 forecast hours per
  cell): the start cell first, the other cached cells for the bilinear
  interpolation. A scenario: its 48 h series, replayed from the chosen start
  hour on the chosen date (the archive's hour labels are the local hours of
  the replay; the sun follows the chosen date).
- Frozen once: at the run's start, by hand as in the autoplay (35.1 A: a
  long manual run is never updated by a newer forecast), and at the ghost
  popover's opening (scenario: per chosen day). No network call during a run
  (`hold` of the fetch while a run is Running or Paused).
- Determinism input: `live:<issue ms>` (the cache entry's instant) or
  `scenario:<id>:v2`.
- Start window: now → +24 h (ghost popover with « Du jour », Sac cursor); a
  run lasts 24 h at most (US-32), so it stays within the 48 h.
- Beyond the last row: the last hour persists (precipitation included),
  signalled once (« Au-delà de la prévision · conditions de 21 h maintenues »),
  in the bilan and the ghost's line.

### Interpolation in the 1 s step (f64, no clock, no randomness)

| Quantity | Open-Meteo value | At simulated time t |
|---|---|---|
| T, RH, cloud cover, visibility | instant at the full hour | linear between h and h + 1 |
| Wind, gusts | instant | linear speed, direction by the shortest arc (350° → 10° gives 0° at h 30) |
| Precipitation, snowfall | sum of the hour before | rates at the hour's middle (h − 0,5), linear between middles; node values corrected once (`¾ aₕ + (aₕ₋₁ + aₕ₊₁)/8 = rₕ`, projected Jacobi, ≥ 0) so each wet hour keeps its sum (within 5 %; a dry hour next to a downpour receives the ramp's spill) |
| `weather_code` | category | not interpolated: the hour containing t (storm alert only) |

Space: bilinear between the centres of the cached neighbouring cells
(weights renormalised over the present ones), then the US-30 gradient
(6,5 °C / 1 000 m) from the blended cell elevation to the runner. Measured
cost (release, native): 0,00027 ms per step for the interpolation and the
ground update (budget 0,002 ms).

### Phase, soil humidity H, fresh snow (at the runner)

- Phase: snow if T ≤ 0 °C, rain if T ≥ 2 °C, linear mix between (the cell's
  rain / snow split is not reused).
- H ∈ [0, 1]: +1 per mm of liquid water received (rain, or snow melting above
  0 °C), capped at 1; exponential drying τ = 3 h above 5 °C, 8 h between 0
  and 5 °C, none at 0 °C and below. « Sol mouillé » for H ≥ 0,5. Grip
  `+0,05 × H` on rock and scree (`m_tech_with_wetness`).
- Fresh snow: ≥ 1 mm of snow-phase water over the last 6 simulated hours
  (a ring of 360 one-minute buckets): counted as « Neige » for US-34 and as
  snow for the grip.
- Initial state: the series' past (12 h at most) played by minutes at the
  start point.
- Consumers fed each step (laws unchanged): grip, « ressenti », US-31 IREQ
  and wetting, US-29 sweat (apparent T), US-34 frozen state (T ≤ 0 °C with H
  ≥ 0,5 or snow → précarious progression, then crampons by the policy).

### Scenarios (`scenarios-meteo.v2.json`, version 2)

Open-Meteo Historical Weather API (reanalysis, CC BY 4.0), consulted 12 Dec.
2026; one row per hour (`t_c, rh_pct, precip_mm, rain_mm, snowfall_cm,
cloud_pct, wind_kmh, wind_dir_deg, gust_kmh, code`), 48 rows (source day and
next day). Hours: the labels returned with `timezone=Europe/Paris` (the API
answered a fixed `utc_offset_seconds = 3600`), replayed as local hours.

| Scenario | Source day | Cell |
|---|---|---|
| Beau froid, Chaud, Vent fort, Pluie, Neige (US-30, extended to 48 h) | 24 janv. 2022, 23 août 2023, 1er févr. 2022, 25 août 2022, 23 févr. 2023 | query 42,65 N 0,65 E → 42,636 N 0,664 E, 2 810 m |
| Averse orageuse d'après-midi | 3 juil. 2025 | 42,636 N 0,664 E, 2 342 m (Renclusa) |
| Crête : vent et neige | 29 janv. 2025 | idem |
| Éclaircie matinale et dégel | 7 avr. 2025 | idem |
| Pluie puis regel | 23 oct. 2025 | idem |

`visibility` is null in the reanalysis: fallback (hypothesis) 30 km dry,
300 m in cloud (RH ≥ 97 % and cover ≥ 95 %), 8 km × R^−0,6 in rain,
1,5 km × R^−0,7 in snow, at least 100 m. No thunderstorm code in the
reanalysis: the storm alert exists only with the live forecast (D35-8).
Outside a run, a scenario still shows its single source hour (US-30).

### Scene (uniforms only, no new pass)

- Light: the interpolated cloud cover drives the US-30 attenuation
  continuously (the hour stays master).
- Haze: Koschmieder `σ = 3,912 / V` beyond the clear reference (V ≥ 30 km
  adds nothing to the US-18 haze), in `wind.w`, combined with the height fog
  by the maximum in `fog_amount`.
- Particles: density ∝ rate, rain / snow mix by the phase (`weather.y` from
  1 to 2, per-particle choice), at most 10 % of the budget per real second
  (`limit_density`).
- Wet ground: `pad1.w` = H; mineral ground darker (× 1 − 0,35 H) and glossy.
- Wind sway: the interpolated wind (off at tier 2 and with
  `prefers-reduced-motion`, as before).
- Lightning: live codes 95 / 96 / 99 only, a 120 ms ambient flash, at most
  one every 8 s (plus 0–6 s of irregularity), none with
  `prefers-reduced-motion`, no sound.

### HUD, Sac, alerts

- Pill: interpolated values and the 60 min trend — « 2 °C ↘ · vent
  25 km/h ↗ · neige dans 40 min » (T crossing 0 °C, mean wind +15 km/h or
  more, a precipitation ≥ 0,1 mm/h starting or stopping).
- « Orage annoncé dans 30 min » (live codes 95 / 96 / 99 of the current cell
  within 30 simulated minutes, one alert per episode): pause on alert in the
  autoplay, pill by hand, « 1:30 · Orage annoncé · continué » in the ghost.
- Sac (O): the Météo banner gets an unfoldable hourly band from the chosen
  start to the estimated arrival + 2 h, at the planned point of the route
  (US-27 estimate spread along the route in proportion to the distance; the
  run's route, « Partir en Réaliste », or the route in focus in Découvrir),
  else 6 h + 2 h at the reference point. Each column (the hour starting
  there): icon, T and ressenti, mean wind · gust, precipitation bar (rain or
  snow by the phase there), water point, crampons pictogram when the US-34
  frozen state is forecast (H played along the plan); chips « Du jour » and
  the nine scenarios with their source day; start cursor now → +24 h by
  quarter hours; « au-delà de la prévision » marker; « Vigilance : … » and
  « Gel prévu au-dessus de 2 900 m dès 9 h 30 »; attribution. Refuges on
  the way come with US-36 (`BandPlan::stops`).

### Hooks (US-35)

- `pyren3dMeteoInfo().evolution`: origin key, rows, frozen flag, the
  interpolated sample, the runner's T / phase / wet / fresh snow, H, the 6 h
  snow water, frozen state, aggregates, trend, pill line, storm and horizon
  notes, weather events. `render` gains `snowMix`, `wet`, `sigmaVis`,
  `shownDensity`, `maxDensityChangePerS`, `flash`, `flashes`,
  `reducedMotion`.
- `pyren3dMeteoSet({ series: { scenario: 'averse-orageuse', stormHours: [13] } })`
  injects a synthetic live series (today's date, codes 95 at those hours);
  `({ series: { startS, elevation, rows: [[…], …] } })`; `({ series: null })`;
  `({ reducedMotion: true | false | null })`.
- `pyren3dSacSet({ bandOpen, depart: <Unix s>, meteo: 'pluie-regel' })`;
  `pyren3dSacInfo().meteoBand` (columns, freeze line, vigilance, crampons,
  horizon, cursor, credit).
