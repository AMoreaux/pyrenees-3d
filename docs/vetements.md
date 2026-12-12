# Vêtements et bilan thermique (US-31)

Choose the layers before leaving so that cold, wind, rain and heat have a
consistent effect. Published frame: IREQ (ISO 11079) for the cold; garment
types in the ISO 9920 spirit; PHS (ISO 7933) as the planned evolution for the
heat. **Version simplifiée v1 (explicit hypothesis):** the effective
insulation of the worn layers is compared with IREQ computed from the US-25
metabolism and the local US-30 weather.

Code: `crates/pyren3d-terrain/src/physio/thermique.rs` (model, layers, run)
and `thermique_ui.rs` (wording, markup); parameters in
`physio/modele-physio.v1.json` (`vetements`, notes `vetements_*`); viewer in
`crates/pyren3d-viewer/src/sac.rs`, `app_sac.rs`, `app_trail.rs`.

> The ISO 9920 and ISO 11079 texts were **not** accessed. No clo value is
> presented as copied from ISO 9920; the IREQ equations are those of the IREQ
> program published by Holmér (Lund University) with ISO 11079, reproduced
> from that program — to verify against the standard before calling them
> exact. The UI says « clo indicatif · à confirmer (ISO 9920) » and « Valeurs
> de clo et plage IREQ indicatives ».

## Layers (Vêtements column of the Sac)

Typed by the user: name (≤ 40 characters), type, mass (1–3 000 g),
« Imperméable », optional clo (0–3; empty = the type's default), worn at the
start (switch, as in MockSac). « + Ajouter une couche », Modifier, ×; at most
12 layers.

| Type (key) | Default clo | ASHRAE garment it is taken from |
| --- | --- | --- |
| Maillot manches courtes (`maillot_court`) | 0,08 | T-shirt |
| Maillot manches longues (`maillot_long`) | 0,20 | long underwear top |
| Short (`short`) | 0,06 | short shorts |
| Collant long (`collant`) | 0,15 | long underwear bottoms |
| Pantalon, surpantalon (`pantalon`) | 0,15 | straight trousers, thin |
| Polaire, pull (`polaire`) | 0,25 | long-sleeve sweater, thin |
| Veste coupe-vent ou imperméable (`veste`) | 0,36 | jacket, thin |
| Veste isolante (`veste_isolante`) | 0,44 | jacket, thick |
| Autre (`autre`) | — (clo required) | — |

Source of the defaults: garment insulation values published by ASHRAE
(ANSI/ASHRAE Standard 55, garment table; ASHRAE Handbook Fundamentals ch. 9,
after McCullough and Jones). Named designer hypothesis, **à vérifier contre
l'ISO 9920**; a light trail shell probably insulates less than « jacket,
thin »: the user can type the clo.

**Sum (hypothesis):** basic insulation `I_cl = Σ I_clu` of the worn layers
(ASHRAE summation rule). The ISO 9920 regression `0,835 Σ + 0,161` is not used.
1 clo = 0,155 m²·K/W.

**Mass:** every layer, worn or packed, is carried: it adds in « Masse du
sac » (`Sac::mass_g`) and in the live carried mass of the Réaliste
(`Modifiers::carried_kg`, Minetti's cost per kg of body + load —
approximation known to be imperfect depending on where the load sits).

No layer typed: the thermal balance is inactive — no state, `g_V = 1`, no
Souffle change; the Réaliste is the US-29 one bit for bit.

## IREQ (ISO 11079)

Steady state, `W = 0`, `t_r = t_a` (hypotheses). `M` in W/m².

- `C_res = 0,0014 M (t_ex − t_a)`, `E_res = 0,0173 M (p_ex − p_a)`,
  `t_ex = 29 + 0,2 t_a`, `p(t) = 0,1333 exp(18,6686 − 4030,183 / (t + 235))` kPa,
  `p_a = RH · p(t_a)`.
- IREQ_min: `t_sk = 33,34 − 0,0354 M`, `w = 0,06`; IREQ_neutral:
  `t_sk = 35,7 − 0,0285 M`, `w = 0,001 M`.
- `I_a,r = 0,092 exp(−0,15 v_ar − 0,22 w_walk) − 0,0045` m²·K/W.
- `E = w (p_sk,s − p_a) / R_e,T`, `R_e,T = 0,06 / 0,38 · (I_a,r + IREQ)`.
- `t_cl = t_sk − IREQ (M − E_res − C_res − E)`, `f_cl = 1 + 1,97 IREQ`,
  `h_r = 5,67·10⁻⁸ · 0,95 · 0,77 · ((t_cl+273)⁴ − (t_r+273)⁴) / (t_cl − t_r)`,
  `h_c = 1 / I_a,r − h_r`, `R = f_cl h_r (t_cl − t_r)`, `C = f_cl h_c (t_cl − t_a)`.
- IREQ solves `M − E_res − C_res − E − R − C = 0` (bisection on [0 ; 2]
  m²·K/W; 0 when nothing is needed).

Order of magnitude (tests): light work 90 W/m² at −10 °C, still air: IREQ_min
≈ 3,1 clo, IREQ_neutral ≈ 3,4 clo; running 400 W/m² at −5 °C, v_ar 4,5 m/s:
≈ 0,26 / 0,48 clo; standing (50 W/m²) at −5 °C: > 5 clo.

**Domain:** ISO 11079 applies to `t_a ≤ +10 °C`. Above, the Sac bar says
« hors domaine IREQ (> 10 °C) », « Froid » is impossible, and « Chaud » keeps
the same rule on the extrapolated IREQ_neutral (with the floor below).

### Inputs

- `M` = whole-body metabolic power of the US-25 model (`Readout::power_w`,
  VO2 × 20,9 kJ/L) / Du Bois area `A = 0,202 m^0,425 h^0,725` (Du Bois and Du
  Bois 1916; no height in the profile: 1,75 m, hypothesis).
  - Réaliste: the current effort; it falls to rest in 60 s when standing, so
    stopping in the cold chills.
  - Sac bar (« à l'effort prévu »): the middle of zone 2 on the flat at the
    banner's altitude (the US-25 / US-27 reference effort) and its speed.
- Air: `t_a = Conditions::t_c` at the runner, `RH = rh_pct`.
- Wind at body height = 10 m wind × 2/3 (factor of the JAG/TI 2001 wind
  chill, hypothesis). Relative air velocity `v_ar = √(v_wind² + v_run²)`
  (mean wind direction, hypothesis), clamped to [0,4 ; 10] m/s (the I_a,r
  fit degenerates at high speed). Walking-speed term `min(v_run, 1,2)`.

## Effective insulation

1. **Wetting (hypothesis):** under rain or snow (`precip_mm_h ≥ 0,1`), each
   worn non-waterproof layer loses 50 % of its clo, unless a waterproof layer
   is worn — it is supposed on top and protects those under it. No
   accumulation nor drying; sweat wetting is out of scope.
2. **Wind and movement:** resultant insulation of the ISO 7933:2004 PHS
   program (Malchaire et al. 2001; the ISO 9920 dynamic correction):
   `I_T = I_cl + 0,111 / f_cl`;
   `CORcl = min(1, 1,044 exp((0,066 v − 0,398) v + (0,094 w − 0,378) w))`;
   `CORia = min(1, exp((0,047 v − 0,472) v + (0,117 w − 0,342) w))`, with
   `v = min(v_ar, 3)`, `w = min(v_run, 1,5)`; `CORtot = CORcl`, interpolated
   with CORia below 0,6 clo; `I_cl,r = I_T · CORtot − CORia · 0,111 / f_cl`.
   Example: 1 clo → 0,94 clo standing, 0,46 clo running at 3 m/s in 4,5 m/s
   relative air.

Air permeability of the fabrics (ISO 11079's `p`) is not modelled.

## Thermal state and effects

- Raw: **Froid** when `I_cl,r < IREQ_min` (domain only); **Chaud** when
  `I_cl,r > max(IREQ_neutral, 0,2 clo)` — the 0,2 clo floor (hypothesis)
  means a light running kit never counts as over-dressed; **Confort**
  otherwise.
- A change must last **30 s** (`maintien_s`) to be retained (no flicker).
  The session starts in Confort.
- **Froid** (page US-31, « volontairement doux »): HR and the intensity cap
  unchanged; the Souffle recharges 30 % slower
  (`Modifiers::souffle_refill_scale = 0,70`, `souffle_recharge_froid = 0,30`);
  pill « Vous avez froid · Sac : O » for 6 s on entering, again every 10 min
  in Froid. It never replaces low reserves, the 45 min reminder,
  « Déshydratation » or « Remplissage »; it may replace « Point d'eau » or
  « Flasques vides ».
- **Chaud:** `g_V = min(1,5 ; 1 + 0,5 × excess)` (excess in clo above
  `max(IREQ_neutral, 0,2)`), times the US-29 sweat. More sweat → a lower
  replaced share and a larger deficit → the US-29 drift factor (Hamilton) and,
  beyond −2 %, the cap. No second drift path. `g_V = 1` in Confort and Froid.

## Réaliste

- HUD: « Thermique » cell next to Eau (with layers): `confort`, `froid`
  (cyan), `chaud` (amber), « · couche 25 s » during a change; « — » without
  weather.
- Sac (no new key; O; opening it does not pause): the run's layers with
  « Mettre » / « Retirer ». Each change counts at once and stands the runner
  **30 s** (like « Remplir »); one at a time, not in pause, not during a
  refill. Pill « Changement de couche · 25 s ».
- The run's layers follow the preparation until a layer is changed; a new
  session starts with the layers as at the start.
- Bilan: « Thermique — froid 5 min · confort 1 h 02 · chaud 0 min ·
  changements de couche : 2 » (with clothing and weather).
- Course libre arcade, Rejeu, profile: unchanged. Multiplayer (US-24):
  nothing new is broadcast, the outfit colour stays the only visual identity
  (PO 6.11).

## Sac bar

« Isolation portée vs requise (ISO 11079) · à l'effort prévu »: the band
[IREQ_min, IREQ_neutral] (« plage requise », cyan) and the « porté » marker
(layers worn at the start, wetted and corrected for wind and speed), for the
**forecast hour still to come with the highest IREQ_min** at the banner's
altitude (temperature by the 6,5 °C/km gradient, the hour's wind and
precipitation, the current humidity — the hours have none). Without a
forecast: the values in use now (scenario, fallback). Caption: « zone 2 ·
2 400 m · 14 h : −3 °C, vent 20 km/h ». Above +10 °C: « hors domaine IREQ
(> 10 °C) », marker only. Without a profile: « Profil requis pour l'effort
prévu ». The banner above keeps the Open-Meteo credit. Footnote: clo and
IREQ indicative.

## Persistence

- Local: the `vetements` array of the Sac's `localStorage` object
  (`pyren3d.sac.v1`, version unchanged). Sacs saved before load with no
  layer; invalid items are dropped (sanitising load).
- Account: `public.sac.vetements` jsonb, **nullable** (null = no layer), check
  constraint `sac_vetements_check` (array, ≤ 12 items, ≤ 8 kB), owner-only RLS
  unchanged (`supabase/migrations/20261211220000_vetements.sql`, idempotent).
  A table without the column: the layers stay on this device, one discreet
  message, no retry loop (`CLOTHING_COLUMN`).
- Clothing is not health data: no consent step.

## Parameters (`modele-physio.v1.json`, `vetements`)

`clo_defaut`, `taille_hypothese_m` 1,75, `vent_hauteur_corps` 0,67,
`v_ar_min_mps` 0,4, `v_ar_max_mps` 10, `marche_max_mps` 1,2,
`domaine_t_max_c` 10, `mouillage_perte` 0,5, `mouillage_seuil_mm_h` 0,1,
`souffle_recharge_froid` 0,30, `chaud_plancher_neutre_clo` 0,2,
`g_v_pente_par_clo` 0,5, `g_v_max` 1,5, `maintien_s` 30, `changement_s` 30,
`rappel_froid_s` 600. Each has its note (`vetements_*`).

## Limits

ISO texts not accessed (formulas from the published programs, to verify);
clo defaults approximate; no permeability, no sweat wetting, no drying; the
waterproof layer is supposed outermost whatever the Sac's order; `t_r = t_a`
(no sun, no radiation from snow); the effect on the pace is deliberately
limited to the Souffle (no simple published law).

## Hooks (dev, headless tests)

- `pyren3dSacSet({ vetements: [{ nom, type, masse_g, impermeable, clo,
  portee_au_depart }] })` replaces the layers (refused items listed as
  `refusedVetements`).
- `pyren3dSacLayer(index)`: « Mettre / Retirer » of the run's layer.
- `pyren3dSacInfo()`: `vetements`, `clothingMassG`, `clothing` (the run's
  layers, state, gV, IREQ, change countdown, `toggleAvailable`),
  `isolationBar`, `coldShown`, `clothingColumnMissing`.
- `pyren3dRealisteInfo().physio.thermal`: state, raw state, M (W/m²), v_ar,
  IREQ_min / neutral, worn and effective clo, wetted, gV, times, band times,
  changes, events; `physio.souffleRefillScale`; `lastBilan.thermal`.
- `pyren3dRealisteSet({ advance_s, moving })` ticks the balance with the
  weather at the runner.

## US-32 (implemented, [`sortie.md`](sortie.md))

- Autoplay « Vêtements » policy (`sortie::sim`, « Automatique »): same state for 5 min simulated
  (`Thermal::state`, `Thermal::state_s`) → add the most insulating packed
  layer (`most_insulating_packed`), or the waterproof one under rain
  (`waterproof_packed`, `Balance::wetted`), or remove the outer layer when
  hot (`outer_worn`), through `Realiste::toggle_layer` (30 s each).
- Alert « Froid persistant sans couche disponible »: `state() == Froid` and
  `most_insulating_packed() == None`.
- Bilan rows « Part du temps sous / dans / au-dessus de la plage IREQ »
  (`ThermalBilan::band_s`), « temps Vous avez froid » (`froid_s`),
  « changements de couche » (`changes`).
- Timestamped events: `Thermal::events` (`t_s` session time, index, worn);
  the GPX immobile points of a change are the 30 s of `change_left_s`.

Nothing of the clothing is ever broadcast by the multiplayer (US-24).

## US-38: catalogue copies

A layer can be copied from the US-38 catalogue: ISO 9920 type, mass,
waterproof, and a new « coupe-vent » flag (stored and shown; the engine still
reads the type's clo, D38-10: a product clo is accepted only with its
origin). The layer form gets a « Coupe-vent » switch. See
[`catalogue.md`](catalogue.md).
