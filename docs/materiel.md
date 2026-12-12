# Matériel d'alpinisme (US-34)

The high summits of the massif — Aneto by the glacier, Maladeta, couloirs
and steep névés — ask for a real preparation in Trail Réaliste. The player
packs crampons, piolet and bâtons in the Sac (**O**); on snow, ice and frozen
ground the right gear makes the terrain practicable; without it the runner
slows down sharply, then the step is refused beyond a clear threshold.

**No published physiological constant is added.** Every threshold, malus,
cap, duration and the hysteresis are named designer hypotheses in
`modele-physio.v1.json` (group `materiel`, notes `materiel_*`), recalibrable.
**PO decision 34.1 = A:** the bâtons count only as mass; the parameter
`materiel.batons.facteur_cout = 1.0` is kept, neutral and read by nothing,
until a published source is extracted.

Scope: Trail Réaliste (manual and autoplay), the US-32 ghost (GPX),
Découvrir (US-27). Unchanged: Course libre arcade (glacier × 0,7, 50° refusal,
US-21 névés without effect), Rejeu (the track decides), the multiplayer
(nothing broadcast, packet format unchanged, PO 6.11). Out of scope:
crevasses, rope, avalanches, slides and falls, alpine grades, 3D accessories
on the runner (D34-11).

## Code map

| Where | What |
| --- | --- |
| `crates/pyren3d-terrain/src/physio/materiel.rs` | Sac rows (`MaterielSac`, local key, row column), winter classes and θ (`ground_at`, `theta_at`, `neve_at`, `GroundCache`), weather at a point (`wx_at`), the matrix (`classify`, `need_of`, `evaluate`), the refusal (`step_allowed`), gestures (`Gesture`, `GearRun`), texts, route need (Découvrir badge, filter) |
| `crates/pyren3d-terrain/src/physio/materiel_ui.rs` | Sac section, mass line, blocking / approach / rock / freeze pills, bilan rows, Découvrir badge and filter chips, the ghost's « Ajouter au Sac » |
| `crates/pyren3d-terrain/src/physio/session.rs` | `Realiste::gear`: carried mass, gestures standing still, gesture timer |
| `crates/pyren3d-terrain/src/physio/model.rs` | `Modifiers::{v_max_mps, walk_only}`, `speed_for_power_with` (cap and forced walk) |
| `crates/pyren3d-terrain/src/sortie/route.rs` | `ProfilePoint::ground`, `RouteProfile::enrich_ground` (D32-16) |
| `crates/pyren3d-terrain/src/sortie/sim.rs` | the matrix in the single 1 s step, the refusal scan along the route, the policy « Matériel », alerts, events, ghost stop |
| `crates/pyren3d-terrain/src/sortie/{bilan,text,ui}.rs` | grandeur « Matériel (US-34) », alert labels and dialog |
| `crates/pyren3d-terrain/src/fantome/{generate,gpx_out}.rs` | « Partiel » by refusal, `GhostGear`, `<desc>` sentence, `<p3d:materiel>` |
| `crates/pyren3d-terrain/src/discover/routes.rs` | `Filters::materiel`, `select_with_gear` |
| `crates/pyren3d-viewer/src/app_materiel.rs` | pills, gestures by button, hooks, Découvrir edge sampling |
| `crates/pyren3d-viewer/src/app_trail.rs` | per-frame matrix and refusal by hand, HUD status line |
| `crates/pyren3d-viewer/src/sac.rs`, `app_sac.rs` | the section, persistence, mass line, itinerary hint |
| `supabase/migrations/20261212100000_materiel.sql` | nullable `public.sac.materiel` |

Tests: `physio/materiel/tests.rs`, `physio/materiel_ui.rs`,
`sortie/tests_materiel.rs` (native, `cargo test`).

## Sac « Matériel technique »

Under the Vêtements column: three fixed rows, each with « Emporté » (switch)
and a mass typed by the user (0,01–3 kg, decimal comma), badge « masses :
hypothèses ».

| Item | Proposed mass (designer hypothesis) | Role | Gesture |
| --- | --- | --- | --- |
| Crampons (paire) | 0,90 kg | lift the « sans crampons » slowdown and the first refusal | Chausser 2 min, déchausser 1 min |
| Piolet | 0,50 kg | with crampons, lifts the second refusal | Sortir / ranger 15 s (stows the bâtons) |
| Bâtons (paire) | 0,40 kg | mass only (34.1 A) | Sortir / ranger 15 s |

Every carried item joins `carried_kg` **to the gram** (worn, in hand or
packed: the model does not place the load, a limit already documented by
US-31). « Masse du sac 3,9 kg dont matériel 1,8 kg ». In a run each row
shows « au sac / aux pieds / en main » and its gesture button; the gear is
never consumed (neither the autoplay nor the ghost changes the Sac). With a
followed itinerary the section adds « Itinéraire suivi », its badge and the
thresholds of the classes it crosses.

Storage: local key `pyren3d.materiel.v1` next to the Sac's, and the column
`materiel` of the owner's `public.sac` row, written only when the table has
it. Before the migration the app keeps working: « Compte : le matériel
technique est gardé sur cet appareil (base du compte à mettre à jour) ».

## Classes and θ (D34-4)

Fixed before the start, per metre of the US-32 route profile (and per 2 m
cell around the runner by hand, sampled once and cached):

| Class | Definition |
| --- | --- |
| Glacier | inside an OSM `natural=glacier` polygon (US-21 extract). Always ice. |
| Neige | the US-25 `snow` surface (OSM), fresh snow of US-30 at this altitude (evaluated each step), or a **névé of the model**: the US-21 Relief rule (`neve_probability` with `PhotoRule::Relief`: effective altitude Δ = 250 m, slope, aspect, concavity) ≥ `neve_seuil_probabilite` = 0,5 |
| Gelé (state) | local T ≤ 0 °C (cell temperature brought to the altitude at 6,5 °C / 1 000 m) and (neige or wet ground); on snow « neige dure », on trail / rock / scree « verglas » |

θ is the steepest terrain slope: the DEM gradient by central differences
over ± 12,5 m (smoothed over 25 m), not the slope along the movement. The
US-22 50° rule keeps the slope along the movement.

Névés and habillage: in Photo and Mélange the drawn névés follow the photo
(US-21, decision 17) while the model always follows the Relief rule, so the
game, the autoplay and the ghost without rendering agree. The HUD says what
the model sees (« névé (modèle) · 28° »), and the help explains it.

## Matrix (D34-5)

| Terrain | Slowed without crampons | Crampons required beyond | Crampons + piolet beyond | Malus « sans matériel » |
| --- | --- | --- | --- | --- |
| Snow not frozen | θ > 20° | 30° | 40° | +0,30 |
| Hard snow or verglas | from 0° | 15° | 30° | +0,40 |
| Glacier | from 0° | 10° | 30° | +0,40 |
| Trail, rock, scree not frozen | — | — | — | — |

* Good gear on snow, ice or frozen ground: the US-25 surface malus only,
  **walking gait forced**, **1,2 m/s** at most (`crampons.v_max_mps`), up and
  down: it replaces the US-25 descent cap 5 m/s / m_tech.
* Without the gear, between « ralenti » and « crampons requis »: the malus
  joins m_tech and **0,6 m/s** at most (`sans.v_max_mps`). T3 glacier at 8°:
  m_tech = 1,10 + 0,20 + 0,40 = 1,70 (tested).
* Crampons on dry ground: +0,15 (`crampons.hors_neige`), same 1,2 m/s.
* Piolet in hand, bâtons: no effect on the cost (D34-3).
* Frozen ground without crampons: « progression précaire », +0,40 and
  0,6 m/s (`precaire`).

Implementation: `evaluate` returns the extra m_tech, the cap and the
walking flag; the run's step adds the malus to `m_tech_with_grip` and puts
the cap and the gait in `Modifiers` (`speed_for_power_with`). HR and the
metabolic power are unchanged by the caps (as with the US-25 descent cap).

## Refusal (D34-7) and précarious progression (D34-8)

A step into a point whose gear is missing is refused; the runner stands,
can turn and go back (`step_allowed`). By hand the refusal runs every frame
in `app_trail.rs`, **after** the US-22 checks (the 50° rule stays first:
no gear lifts it). Along a route (autoplay, ghost) the step checks each
metre it would enter, in order, and stops at the last practicable one.

When the runner already stands on a point that asks for missing gear — a
freeze under the feet (US-35 evolution) or a teleport — moving to a point
of equal or gentler θ stays allowed (précarious progression), a steeper one
is refused: the runner is never frozen in place.

Persistent pill (top centre, accent border, while the refusal lasts):
« Crampons requis · glacier 14° », « Piolet requis · neige 34° »,
« Crampons et piolet requis · glacier 31° »; line 2 « Pas refusé · demi-tour
possible · le matériel est dans le Sac » with the gesture button (« Chausser
et sortir le piolet · 2 min 15 ») and « Ouvrir le Sac », or « Pas de
crampons dans le Sac · faites demi-tour ». HUD: « glacier · 31° · crampons
aux pieds · piolet au sac », θ and the speed in accent when refused.

Other pills (one at a time, refusal first): freeze « Le sol gèle ·
progression précaire » with « Chausser (2 min) »; approach with a route
(150 m before the first point that asks for gear) « Glacier dans 150 m ·
crampons requis au-delà de 10° » with the gesture; « Crampons sur le
rocher » with « Déchausser (1 min) ». No key: buttons, mouse and Tab; the
shortcut table is unchanged.

## Gestures (D34-6)

Standing stops like a US-31 layer change: in the total time, not in the
moving time, no direction key interrupts them (« Chaussage · 1:12
restante »), Space pauses. The state applies at the end of the gesture.
Combined gestures run in sequence (chausser then piolet, 2 min 15).

« Automatique » (autoplay and ghost), decided inside the 1 s step:
* chausser / sortir le piolet at the last practicable metre before the
  first point that requires them (only when the Sac holds them);
* bâtons out at the start if carried; stowed when the piolet comes out,
  out again when it is stowed (same 15 s gesture);
* piolet stowed, then crampons off, after 150 m without need and only if
  nothing requires them in the next 300 m (hysteresis);
* « besoin » for the crampons: the point slows or blocks a runner without
  them; « exige »: beyond the crampons threshold.

Alerts (US-32 policy « Matériel »): missing gear absent from the Sac → pause
on alert « Reprendre la main » / « Terminer la sortie », Space gives the hand
back at ×1 on the spot; « Me demander » with the gear in the Sac → the alert
proposes the gesture (Space without it also gives the hand back: the
autoplay cannot go on); a freeze under the feet without crampons → « Le sol
gèle · chausser les crampons ? » (the action chausser when carried).

Determinism: the gestures are decided and executed in the step, from the
frozen profile and the weather fixed at the start; ×1, ×50 and the ghost
put on and take off the gear at the same simulated seconds and write the
same trkpts (tested).

## Ghost, bilan, GPX

* Refusal → the ghost stops at the last practicable point, « Partiel »,
  name « (partiel) », alert « 2:41 · Bloqué · crampons requis (glacier 14°)
  · s'arrête à 6,1 km »; the mini-summary offers « Ajouter au Sac :
  crampons, piolet » (opens the Sac).
* Freeze → it continues in précarious progression, « 3:05 · Sol gelé sans
  crampons · 6 min en progression précaire ».
* 120 / 60 immobile `<trkpt>` for chausser / déchausser.
* `<desc>` after « Zone d'effort cible »: « Matériel : crampons, piolet,
  bâtons (1,8 kg). » or « Matériel : aucun. », and « Bloqué : crampons requis
  (glacier 14°) à 6,1 km. ». Still no profile value.
* `<p3d:materiel>crampons,piolet,batons</p3d:materiel>` in `<p3d:fantome>`
  (empty if none); the M4 detection only reads the namespace.
* Bilan grandeur « Matériel (US-34) »: carried gear and its mass, time in
  crampons, gestures (time, duration), précarious time, refusals (time,
  place, cause).

## Découvrir (US-27)

Each route gets a badge from its own edges (sampled every 5 m, cached per
edge): « Crampons » or « Crampons + piolet » (glacier or model névé, always
there), « Crampons selon météo » (only the frozen state with the chosen
weather asks for it). Strict filter « Matériel technique : Tous / Aucun /
Crampons / Crampons et piolet » (6.7). Without the required gear in the
Sac: amber « Matériel manquant dans le Sac ». The estimated time is
unchanged (it assumes the required gear and no gesture).

## Budget

The matrix of one step (weather at the altitude + evaluation at the runner
and the metres entered) is measured by
`matrix_evaluation_fits_the_step_budget` (≤ 0,03 ms, debug build). The
classes and θ of a route are computed once when its profile is built
(`pyren3dMaterielInfo().profileMs`); by hand, one 2 m cell is sampled once
(13 DEM reads and one polygon test) and cached.

## Hooks (dev, headless tests; never broadcast)

* `pyren3dSacSet({ materiel: { crampons: true, piolet: { emporte: true,
  masse_kg: 0.45 } } })`; `pyren3dSacInfo()` reports `materiel`,
  `materielMassG`, `massLine`, `gear`, `gearRoute`, `materielColumnMissing`.
* `pyren3dMaterielSet({ walk: { heading, metres }, weather: { t_c, elevation_m, recent_precip_mm,
  recent_snow_cm } | null, teleport: { x, y }, findGlacier: { minDeg,
  maxDeg }, gesture: "chausser" | ["chausser", "sortir-piolet"], clearCache })`.
* `pyren3dMaterielInfo()`: carried gear, equipment, gesture in progress,
  the matrix at the runner (class, θ, need, missing, précarious, extra
  m_tech, cap), the HUD line, the refusal and its pill, `profileMs`,
  `frameUs`, and `discover.routes[]` (badge, max θ per class, glacier
  share above 10° and 30°, steepest glacier point).
* `pyren3dDecouvrirSet({ filters: { materiel: "aucun" } })`; the results of
  `pyren3dDecouvrirInfo()` carry `gearNeed`, `gearBadge`, `gearMissing`.

## Hypotheses and limits

* All values of the `materiel` group are designer hypotheses (D34-1, D34-5,
  D34-6); none is a published measurement.
* The névé of the model uses a probability threshold of 0,5 on the US-21
  rule (hollows above the effective snow line); the rule knows no season.
* The autoplay checks the frozen state of points ahead with the weather of
  the current second (the series is fixed at the start, so this stays
  deterministic).

## US-35: the frozen state during the run

With an hourly series (US-35) the matrix reads, at each step, the
temperature brought to each point and the runner's ground state: wet when
the soil humidity H ≥ 0,5, fresh snow after ≥ 1 mm of snow-phase water in
the last 6 simulated hours (`sortie::meteo::WxAt::Evolving`). « Pluie puis
regel » on rock: the ground soaked by the morning rain freezes at the first
second where T ≤ 0 °C at the runner with H ≥ 0,5 — précarious progression,
then « Chausser (2 min) » (pill by hand, pause on alert in the autoplay).
The Sac's hourly band forecasts it (crampons pictogram, « Gel prévu
au-dessus de 2 900 m dès 9 h 30 »).

## US-38: catalogue copies and usages

A row can be filled from the US-38 catalogue (« + Ajouter » of « Matériel
technique »): the product's name, its real mass, and its `usages` ⊂ névé /
glacier / pente raide. The matrix counts an item as good gear on its usages
only: crampons without `pente_raide` are as if absent for the refusal where
θ exceeds the piolet threshold of the class row, without `glacier` on a
glacier, without `neve` on snow, névé or frozen ground. Typed rows and Sacs
saved before count for every usage (behaviour above unchanged). Crampons on
but not made for the terrain: no gesture helps, the autoplay pauses on the
alert and the ghost stops (« Partiel »). The bâtons stay mass only (PO 34.1
A). See [`catalogue.md`](catalogue.md).
