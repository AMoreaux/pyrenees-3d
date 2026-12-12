# Hydratation (US-29)

Manage the water carried, the sweat loss and the water points, with an
effect on the heart rate (drift) and, beyond a published threshold, on the
intensity cap. No new key: everything is in the Sac (**O**).

Code (pure, tested natively): `crates/pyren3d-terrain/src/physio/`
`hydratation.rs` (containers, sweat, balance, Boire / Remplir),
`points_eau.rs` (extract, distances, Découvrir filter), `hydratation_ui.rs`
(Eau column, HUD, pills, bilan rows, help texts); the hooks in `model.rs`
(`dehydration_cap`, `Limit::Dehydration`), `session.rs`
(`Realiste::hydration`, `Realiste::mods_now`, `drink`, `refill`), `sac.rs`
(`Sac::contenants`), `profile.rs` (sweat fields). Viewer: `app_water.rs` /
`water.rs` (markers, nearest point), `app_sac.rs` / `sac.rs` (Eau column,
actions, pills), `app_trail.rs` (HUD), `app_discover.rs` (filter).

## Sweat — no universal formula

`sueur (L/h) = taux_profil × g_T × g_I × g_V`, every factor equal to 1 in
the conditions the rate was measured in.

| Term | Rule | Status |
|---|---|---|
| `taux_profil` | Profile, optional, 0,3–3,0 L/h. Empty: **1,0 L/h « à mesurer »** | Published range 0,5–2,0 L/h (ACSM, Sawka et al. 2007); default = PO decision 6.10 |
| Measurement conditions | Profile: « mesuré à … °C » (−10–40, apparent temperature) and the HR zone Z1–Z5 of the effort (its middle, share of VO2R). Without them: 20 °C, Z2 (`temperature_reference_defaut_c`, `zone_reference_defaut`) | Hypothesis |
| `g_T` | `forme_T(T) / forme_T(T_mesure)`, `forme_T` piecewise linear over the apparent temperature (anchors −10 … 40 °C → 0,4 … 1,8), clamped 0,3–2,5. `T` = Steadman's apparent temperature at the runner (US-30 `Conditions::apparent_c`, so the humidity counts); no weather: `T = T_mesure` | Hypothesis, recalibrable |
| `g_I` | `forme_I(f) / forme_I(f_mesure)`, piecewise linear over the intensity `f` (VO2R 0 … 1 → 0,1 … 1,2), clamped 0,1 (resting floor: standing, `f` falls to 0 in 60 s) – 2,0 | Hypothesis, recalibrable |
| `g_V` | 1 | US-31 hook (clothing) |

Planned evolution: the required sweat rate of the PHS model (ISO 7933)
within its domain. The intensity is the zone because the profile already
speaks in zones (US-26 J / K) and %FCR ≈ %VO2R (Swain and Leutholtz).

Profile form: « Taux de sueur (facultatif) », « Mesuré à (température
ressentie) », zone Z1–Z5, and the weighing help (masse avant − masse après
+ boisson bue, sur 1 h; 1 kg ≈ 1 L). Profiles saved before US-29 load
unchanged. The rate is health data: in the account it is stored with the
rest of the profile only with consent (`profil_physio` columns).

## Fluid balance (Réaliste)

Stepped with the model, pauses excluded (`Realiste::step` does not tick
while paused):

- `perdu += sueur × dt`; `bu` grows by one **gorgée of 150 ml** per click on
  « Boire » (`gorgee_ml`, game hypothesis), taken from the first non-empty
  container, counted at once (no gastric-emptying delay).
- `déficit = max(0, perdu − bu) / masse` (1 L = 1 kg): drinking more than
  the loss creates no surplus. Electrolytes and hyponatraemia are out of
  scope (said in the help).
- **Drift (Hamilton et al. 1991)**: `d_ref` interpolated linearly between
  +5 % / 100 min (full replacement) and +10 % (nothing drunk) by the
  replaced share `bu / perdu` (0–1; nothing lost yet = full replacement).
  The factor `d_ref / 5 % ∈ [1, 2]` multiplies the US-25 drift **and** the
  US-30 heat factor (`hydratation::combined_drift_scale`, applied in
  `Realiste::mods_now`). As the whole drift term is scaled, drinking later
  lowers the displayed drift at once (documented simplification). The
  HR-per-% coefficient of Montain and Coyle 1992 is not used.
- **Cap**: none up to −2 % of body mass; beyond, the reachable intensity is
  capped at `1 − 0,03 × (déficit_% − 2)` of VO2R (−3 % → 0,97, −4 % →
  0,94), hypothesis without claim of measurement; threshold after Sawka
  2007 and Cheuvront and Kenefick 2014. Applied like the low-reserve cap
  (the lower one wins; zone line « déshydratation »).
- **Carried mass**: food left + water left + empty containers →
  `Modifiers::carried_kg` (Minetti per kg of body + load). Empty Sac: 0.

Neutral path: without `Realiste::hydration` (the US-26 / 28 tests) and with
an empty Sac, `mods_now()` is `mods`: bit for bit the earlier step
(tested). Course libre arcade and the multiplayer never see any of it.

## Containers (Eau column)

`Contenant { nom ≤ 40, contenance_l 0,1–3,0, quantite 1–9 (1–6 before
US-38), masse_vide_g 0–1 000 or empty (no default invented),
plein_au_depart (default yes), filtre (US-38, default no) }`, at most 10,
French messages, sanitising load. With a filter in the Sac a source without
a potability tag gets « Remplir et filtrer » (water « filtrée », the source
keeps « potabilité non garantie »; autoplay and ghost refill it without a
pause, decision 38.1 A, see [`catalogue.md`](catalogue.md)). Water at the start and empty
containers count in « Masse du sac ». In the Réaliste: litres left per
container, « Boire » (off in pause or when empty), « Remplir » (see below).
The run follows the preparation until something is drunk or refilled.

## Water points

`tools/extract_water_points.py` builds
`crates/pyren3d-viewer/assets/water-points.geojson` from the 16 raw OSM
`/api/0.6/map` files of the bbox and the US-20 refuges extract:

- `natural=spring` (« source »), `amenity=drinking_water` (« robinet »),
  nodes or ways / relations at their centroid;
- refuges of the US-20 extract whose OSM element has `drinking_water=yes`
  (matched by id);
- potability: tap or `drinking_water=yes` → potable; a spring without the
  tag → « potabilité non garantie »; `drinking_water=no` → excluded (OSM
  says not to drink it).

Run of 11 Dec. 2026 on `/workspace/us19/osmmap`: **45 points**: 21 taps,
24 springs (4 tagged `drinking_water=yes`, **20 « potabilité non
garantie »**), **0 refuges** with water (two refuges of the extract carry
`drinking_water=no`), 0 excluded springs. Not included because outside the
page's list: 2 `man_made=water_tap`, 1 `amenity=lavoir`, 1 camp site with
`drinking_water=yes`. © OpenStreetMap contributors, ODbL (CREDITS.md).

Rules (`visible_m` 500, `remplir_m` 15): blue drops (hollow, dashed for
« potabilité non garantie ») only in the Trail Réaliste within 500 m of the
runner, hidden with U; no layer anywhere else. « Remplir » within 15 m:
every container to full, the runner stands **20 s per container filled**
(`remplissage_s_par_contenant`, game hypothesis of the page's US-32 table)
— `Realiste::speed` is 0 and the step counts as standing until done. A
« potabilité non garantie » source: the button reads « Remplir ? » and the
column says so; filling is allowed.

Pills (one at a time, after « Réserves basses »): « Remplissage · 40 s » >
« Déshydratation −2,4 % · plafond −1 % VO2R · Sac : O » > « Point d'eau ·
Remplir : O » > « Flasques vides · Sac : O ».

## Découvrir (US-27)

« Point d'eau sur le parcours » switch, off by default (the list is then
exactly the US-27 one): keeps the routes passing within 15 m of a water
point, any potability. Rows show « 2 points d'eau · dont 1 potabilité non
garantie ». Estimated times and badges ignore hydration in v1.

## Bilan

With the hydration model (always in the app's Réaliste): « Eau bue 0,8 L »
and « perte sudorale estimée 1,4 L · −1,2 % (au plus bas −1,5 %) ·
remplissages : 1 ». A bilan without it (unit tests of US-26) is unchanged.

## Persistence

- Visitor: the containers in the Sac's `localStorage` copy
  (`pyren3d.sac.v1`, an added `contenants` key; older copies load with
  none); the profile's sweat fields in `pyren3d.profil.v1`.
- Account: `public.sac.contenants` (jsonb array ≤ 10, checked) and
  `public.profil_physio.sweat_rate_l_h`, `sweat_ref_temp_c`,
  `sweat_ref_zone` (nullable, range checks) —
  `supabase/migrations/20261211200000_hydratation.sql`, idempotent. The
  owner-only RLS policies already cover the new columns.
- Before the migration is applied: a save failing on the missing column is
  sent once more without it (the food / the profile are saved; no loop),
  with a discreet message; the water / sweat rate stay in the local copy and
  complete the account's data when it is read back.

## Hooks (dev, headless tests)

- `pyren3dSacInfo()`: `contenants`, `waterStartL`, `water` (stock, left,
  drunk, lost, deficit %, worst, replacement, fluid drift factor, cap,
  sweat L/h with `gT` / `gI` / `gV`, carried kg, refills, nearest point,
  `remplirAvailable`, `boireAvailable`), `sweatLine`, `routeWater`,
  `waterPill`.
- `pyren3dSacSet({ contenants: [...] })`, `pyren3dSacDrink()`,
  `pyren3dSacRefill()`.
- `pyren3dWaterInfo()`: extract loaded, count, visible markers, nearest.
- `pyren3dRealisteSet({ goto_water: index, offset_m })`: the runner 5 m
  south of a water point; with `advance_s` the model steps 1 s at a time
  (sweat included). `pyren3dRealisteInfo().physio`: `carriedKg`,
  `fluidDeficit`, `driftScale`, `refilling`; `lastBilan.hydration`.
- `pyren3dDecouvrirSet({ filters: { water: true } })`;
  `pyren3dProfilSet({ fields: { sweat_rate, sweat_temp, sweat_zone } })`.

## Extension points

- US-31 « Vêtements » (done, [`vetements.md`](vetements.md)): `g_V` from the
  clothing (`sweat_factors_with`, `Hydration::g_v_clothing` set by
  `Realiste::step` from `Thermal::g_v`): 1 in Confort and Froid and without
  clothing, up to 1,5 in « Chaud »; the stronger drift flows only through
  this balance. Clothing mass in `Sac::mass_g` and the live carried mass.
- US-32 « Sortie, autoplay » (done, [`sortie.md`](sortie.md)): the
  automatic « Boire » (every 15 min, whole gorgées of at most the loss since
  the last drink) and « Remplir » (potable point within 15 m of the route,
  20 s per container) call `Realiste::drink` / `Realiste::refill` inside the
  run's 1 s step; a source without potability tag is an alert (« Remplir ? »);
  the bilan's « temps au-delà de −2 % » is `HydrationBilan::beyond_s`; the
  points « à proximité, non utilisés » are the route profile's water points
  (≤ 15 m) passed without a refill.

Nothing of the hydration or the water is ever broadcast by the multiplayer
(US-24).

## US-36: refuges

The refuges of US-20 are water points by type, season and hours
([`refuges.md`](refuges.md)): a guarded refuge or gîte open at the simulated
time fills every container (2 min access + 20 s per container, radius 30 m,
hysteresis 40 m); a non-guarded refuge or a cabane has no water by itself and
points to a US-29 source within 100 m. The `drinking_water=yes` rule of the
extract is still read, but the opening state prevails (D36-9). Counters and
bilans keep sources and refuges apart: « Points d'eau sur l'itinéraire : 3 ·
2 sources, 1 refuge », « 2 remplissages · source à 1:12 · Refugio de la
Renclusa à 2:05 (2 min 40) ». A refuge refill counts in `refills` like a
source refill (totals = sum of the events).
