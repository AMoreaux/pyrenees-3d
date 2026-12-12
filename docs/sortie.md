# Sortie enregistrée, autoplay accéléré, bilan de fin de sortie (US-32)

US-32 gives a run in Trail · Réaliste a start, an end and a result, lets it
run on its own along a route at ×1 to ×50 with exactly the same figures,
summarises it in a bilan screen and exports it as a ghost GPX
([`fantome.md`](fantome.md)). No new physiological constant: the run records,
accelerates, summarises and exports what US-25 / 28 / 29 / 30 / 31 compute.

## Code map

| Part | Where |
| --- | --- |
| Shared route profile (1 m, DEM, slope over 25 m, technicity, water ≤ 15 m) | `crates/pyren3d-terrain/src/sortie/route.rs` |
| Lifecycle, the single 1 s step, policies, alerts, recording | `sortie/sim.rs` |
| Accumulator loop, multipliers, fallback | `sortie/clock.rs` |
| Figures, slope classes, the stored bilan (≤ 500 points) | `sortie/bilan.rs` |
| French labels (alerts, events, chronometers) | `sortie/text.rs` |
| Control bar, guard, pause on alert, bilan screen, « Dernière sortie » | `sortie/ui.rs` |
| Acceptance tests (lifecycle, ×1 = ×50, policies, bilan, ghost) | `sortie/tests.rs` |
| Frame loop (keys, accumulator, autoplay, guard, bilan, ghost popover) | `crates/pyren3d-viewer/src/app_sortie.rs` |
| Page (DOM, `localStorage`, Blob, `beforeunload`, hooks) | `crates/pyren3d-viewer/src/sortie.rs`, `sortie.css` |

The designer hypotheses are named in `modele-physio.v1.json`, groups
`sortie` and `fantome` (notes `sortie_*`, `fantome_*`): 1 s step, moving
threshold 0,2 m/s, frame clamp 0,1 s, 3 steps per frame, fallback after 1 s,
multipliers ×1 ×2 ×5 ×10 ×20 ×50 (×10 the first time), raccrochage 30 m,
slope over 25 m, out of model beyond 50°, straight link ≤ 500 m, drink every
15 min, layers after 5 min, Souffle twice in 10 min, light frozen 1 h before
sunset, keep threshold 1 min / 100 m, `beforeunload` beyond 1 min moving,
≤ 500 points, pills grouped from ×20, `fantome.seuil_pente = 0.05`,
`fantome.duree_max_s = 86 400`.

## Lifecycle (D32-1)

| State | Entry | What runs | Exit |
| --- | --- | --- | --- |
| Prête | entering the Réaliste (B, dock, « Partir en Réaliste ») | timers at 0, nothing recorded | first step, Space, Y |
| En cours · manuel | start, resume, take-back | real time ×1, model at 1 Hz | Space, Y, X, auto-pause |
| En cours · autoplay ×m | Y with a route or a track | m × real time, same 1 s steps | Space, direction key (×1 by hand), X, alert, arrival |
| En pause | Space, auto-pause, alert | clock and physiology frozen (US-26 rule) | Space (mode before), X |
| Terminée | X confirmed, or the guard | frozen | bilan screen, then Prête |

- Entering then leaving the Réaliste without moving gives no bilan and does
  not touch the last one. Pill « Prêt · bougez, Espace ou Y (autoplay) pour
  partir » (6 s); « Dernière sortie interrompue » instead at the next entry
  after a hidden-tab interruption.
- Space pauses / resumes in both modes; a direction key during a pause does
  not resume (pill « En pause · Espace pour reprendre »).
- Auto-pauses (US-22 rules): hidden tab (no resume; the provisional bilan is
  written as « Interrompue »); help « Commandes », search or photo card
  (resume 0,5 s after they close); the Sac (O) pauses the autoplay beyond ×1
  only. T, P and Découvrir do not pause.
- Guard (D32-10): during a run, G, R, B, the dock's ×, another dock segment
  or mode-pill segment, choosing a search result and hiding the followed
  track open « Sortie en cours — 1:32:40. Quitter termine la sortie. » with
  « Continuer la sortie » (focus, Entrée, Échap) and « Terminer et voir le
  bilan » (X). X opens the same dialog; X twice ends. The requested action
  runs once the bilan is closed. `beforeunload` asks the browser to confirm
  beyond 1 min moving.

**Grandeurs.** Total time = simulated seconds from start to end, game pauses
excluded, stops (rest, refills, layer changes) included. Moving time =
simulated seconds at ≥ 0,2 m/s. Distance and D+ / D− with the US-11 rule
(the session's streaming hysteresis). Mean HR over the moving seconds (drift
included), max over the run. Time per zone over the total time (« sous Z1 »
for rest): the zones always sum to the total. Pace = moving time / distance.

## The single step (D32-3, D32-15)

`Sortie::step(Motion)` is the only place where the model advances:
`Motion::Route` (autoplay and ghost, along the profile) or
`Motion::Manual` (by hand: position, metres moved since the last step,
slope, grade, surface, Maj). One `Sample` (position, DEM height, distance,
HR, zone, glycogen share, speed, slope, moving, autoplay) per step;
events (intake, drink, refill, layer, alert, decision, pause, multiplier,
fallback, arrival…) are stamped with the step. Events are split into
*simulation* events (identical at ×1 and ×50) and *game* events (how it was
played: start, pause / resume, decisions, multiplier changes, fallbacks).

By hand, the position integrates every frame (ZQSD stays reactive) and the
model runs at 1 Hz through the accumulator at ×1. US-35 (PO 35.1 A): by
hand as in the autoplay, the weather is frozen at the run's start
(`Sortie::freeze_weather` → `SimWeather::Series`: the cached forecast of the
cells, 12 past + 48 hours, or a scenario's 48 h series replayed from the
start hour) and interpolated at each 1 s step at the runner (see
[`meteo.md`](meteo.md#météo-évolutive-en-cours-de-sortie-us-35)); no
Open-Meteo call happens while a run is Running or Paused (the poll is held).
The step also advances the soil humidity H and the fresh-snow window,
records « Météo rencontrée » (T min / max at the runner and minimal
ressenti, wind and maximal gust, rain and snow water, time under
precipitation, on wet and on frozen ground, storm alerts, horizon passed)
and the events « Début de pluie / de neige », « Fin des précipitations »,
« Gel » (chart marks `debut-pluie`, `debut-neige`, `gel-meteo`), and raises
« Orage annoncé dans 30 min » with the live forecast only (codes 95 / 96 / 99,
pause on alert in the autoplay, a pill by hand). The bilan shows the block
« Météo rencontrée » with the Open-Meteo credit.

**Accumulator (D32-4).** Each frame, the due simulated time (frame clamped
to 0,1 s × multiplier) is consumed by whole 1 s steps, at most 3; the surplus
is dropped. When the loop stays saturated for more than 1 s of real time, the
multiplier falls one notch (pill « ×50 trop rapide pour cette machine ·
×20 »), never raised again. The runner is drawn interpolated between the last
two steps; the gauges show the last step. Determinism: the multiplier only
changes how many steps a frame plays — `one_sample_per_second_and_x1_equals_x50_even_with_a_fallback`
checks identical samples, aggregates, simulation events and alerts with a
fallback at ×50.

## Autoplay (Y)

- Route: US-37 destination clicked on the terrain first, then the US-27
  route of « Partir en Réaliste », else the active track of the Traces
  panel (the open card, else the Rejeu's track), in its recording
  direction. Nothing: pill « Cliquez sur le terrain pour une destination, ou
  choisissez un itinéraire (Découvrir) ou une trace (T) »; since the US-37
  Découvrir no longer opens (D32-6). See [`destination.md`](destination.md).
- Raccrochage: within 30 m the runner joins the nearest metre downstream;
  beyond, « Itinéraire à 420 m · rejoignez-le », with « Placer au départ »
  before the start. No teleport during a run. The speed is always the US-25
  engine's, never the track's timestamps.
- A loop ends after the whole loop (the cursor runs along the profile, not
  by proximity). Arrival: the autoplay stops, the run pauses, « Arrivée · X
  pour terminer, Espace pour continuer à la main ». No automatic end.
- Multipliers ×1 … ×50, J down, K up (no wrap), clickable notches; ×10 the
  first time, then the last one is remembered (`localStorage`
  `pyren3d.sortie.multiplicateur`). By hand J / K stay the effort notches.
  Any direction key during the autoplay takes the hand back at ×1 within the
  frame.
- Scene: chase camera of the Rejeu; IK off from ×4 and clip cadence ×2 at
  most (US-22 rules). Scene time = start + simulated time in 5 min steps
  (« Heure simulée 11:02 » in the bar), clamped to 1 h before sunset
  (decision 25); leaving the Réaliste restores the US-18 time.

### Policies (PO 32.1) and alerts (D32-7, D32-8)

| Domain | « Automatique » (default) | Pause on alert |
| --- | --- | --- |
| Effort | target zone frozen at the launch (bar select) | Souffle emptied twice in 10 min |
| Manger | the Sac's plan (g/h = carbs / planned duration), articles in the Sac's order, a portion once due in full | no plan: the US-28 45 min reminder; Sac empty; low reserves |
| Boire | every 15 min, whole gorgées of at most the loss since the last drink | flasks empty; beyond −2 % |
| Remplir | potable point ≤ 15 m of the route: full refill, 20 s per container | source without potability tag (« Remplir ? ») |
| Vêtements | same thermal state for 5 min: the most insulating packed layer (the waterproof one in the rain), or the outer layer off when hot (30 s) | cold for 5 min with no packed layer |
| Itinéraire | — | slope > 50°, off the DEM / gap, hidden track, sunset |

« Gestion en autoplay » (bar select, remembered): « Automatique, pause sur
alerte » or « Me demander » (no automatic action, every opportunity is an
alert). Space at a pause on alert continues without the proposed action
(the ghost's resolution); the card also offers the action (« Remplir »,
« Baisser d'une zone »…) and « Reprendre la main ». Automatic actions give a
3 s pill, grouped from ×20; alerts are never grouped.

## Bilan (D32-12)

Opens at the end, centred, dark glass, until ×, Échap or « Fermer »; then
summarised in the dock « Dernière sortie (durée, distance, D+) », which
reopens it, also after a reload. Content: header (route or « Sortie libre »,
date, scene start, Terminée / Interrompue, modes with their simulated time,
real time played), six figures, time per zone (duration and %), altitude /
HR / energy chart by distance or time with event marks, Alimentation
(glycogen start / lowest / end, carbs eaten, rate, per article, time under
low reserves), Hydratation (drunk, sweat loss, balance lowest / end, refills,
points nearby not used, time beyond −2 %), Thermique (below / within / above
the IREQ band, « Vous avez froid », layer changes), Souffle emptyings and
target zone, key events, the Open-Meteo credit when a weather value shows,
the comparison with the Découvrir estimate (estimated vs moving, gap %,
computable causes) and « Comparer à cette trace » (US-26 rule; ghosts
excluded). The US-26 8 s card is replaced by this screen (its content is in
it; the US-26 crumbs still drive the comparison).

Storage (6.6): one `localStorage` slot `pyren3d.sortie.bilan.v1`
(aggregates, events, ≤ 500-point series), replaced by each kept run; a run
of less than 1 min moving **and** less than 100 m does not overwrite it.
« Supprimer ce bilan », sign-out and removing the profile delete it (6.3).
Nothing goes to Supabase or Realtime. The full 1 s recording stays in the
tab's memory for « Exporter le fantôme (GPX) » until the next run or a
reload; after a reload the button is disabled with « Export indisponible :
la sortie complète n'est gardée que jusqu'au rechargement ».

## Multiplayer (US-24, PO 32.2)

`PlayMode::TrailAutoplay` (code 5) is the only addition to the packet: beyond
×1 the emitter sends one last position with this mode, then no position at
all (a visitor keeps its `alive` packet; an account its Presence). Others
see the runner frozen with « Nom · Autoplay » and « Trail · Autoplay » in
the list P. Back to ×1, take-back or end: the next tick broadcasts again; a
gap beyond 15 m re-syncs with the existing 150 ms fade. No HR, zone, energy
or ghost data is ever sent. A newcomer during an accelerated autoplay gets
no position until ×1 (strict reading of « aucun paquet de position »).

## Keys

| Action | Code | Context |
| --- | --- | --- |
| Pause / resume | Space | Trail · Réaliste |
| Autoplay / take the hand back | KeyY (new) | Trail · Réaliste |
| Take the hand back | KeyW/A/S/D, arrows | during the autoplay (×1 by hand) |
| Multiplier −1 / +1 | KeyJ / KeyK | autoplay only (zone notches by hand) |
| End the run | KeyX (new) | run in progress or paused: confirmation, X twice ends |
| Close the bilan | Escape | bilan screen |

Y and X are ignored in a text field and with Ctrl, Alt or Meta; elsewhere
than Trail · Réaliste: pill « Disponible en Trail Réaliste ». The help
« Commandes » has a « Trail · Réaliste » subsection.

## Hooks (dev, headless tests; never broadcast)

- `pyren3dSortieInfo()` → JSON: `phase`, `auto`, `multiplier`, `gestion`,
  `clockS`, `samples`, `movingS`, `distanceM`, `cursorD`, `routeM`,
  `routeName`, `events`, `alerts`, `pendingAlert`, `arrived`,
  `realPlayedS`, `sceneUnixS`, `sunFrozen`, `weatherHeld`, `guardOpen`,
  `bilanOpen`, `exportReady`, `mpMode` (`trail-autoplay` beyond ×1),
  `routeChoice`, `activeTrack`, `lastFile`, `bilan`, `ghost`.
- `pyren3dSortieSet({...})`: `autoplay`, `takeBack`, `multiplier`,
  `advance` (N simulated seconds now; `space: true` resolves alerts by
  Space), `pause`, `end`, `confirm`, `guard` (`continue` / `end`),
  `openBilan`, `closeBilan`, `deleteBilan`, `gestion`, `hideTab`,
  `ghost: { source: "discover:<rank>" | "sac" | "bilan", weather, start,
  zone, hr }`, `ghostRunAll`, `ghostDownload: { dry }`, `closeGhost`.
- `pyren3dFantomeFile()` → `{ name, text }` of the last GPX prepared.
- `pyren3dImportGpxText(name, text)` (US-11) imports a GPX text.
- `pyren3dRealisteSet({ advance_s })` now goes through the run's step.

## Deviations and limits

See the report of the story (README « Sortie ») and [`fantome.md`](fantome.md).
Main ones: the 12/6 dashed ribbon of a ghost track is not drawn (badge
only); the Web Worker is replaced by time slicing on the main thread; the
duplicate rule of the tracks did not exist before and is added minimally.

## US-34: policy « Matériel », alerts, bilan

The route profile (D32-16) also carries, per metre, the winter class and θ
(the steepest terrain slope over 25 m), computed once when the profile is
built (main thread, like the rest of the US-32 profile: no Web Worker; time
in `pyren3dMaterielInfo().profileMs`). The single 1 s step applies the
gear matrix at the runner (malus, caps, walking gait in crampons), checks
each metre the second would enter and stops at the last practicable one
when gear is missing. Policy « Matériel » (Automatique): chausser / sortir
le piolet there when the Sac holds them, bâtons out at the start, piolet
stowed and crampons off after 150 m without need and nothing required in
the next 300 m. Pause on alert: gear absent from the Sac (« Reprendre la
main » / « Terminer la sortie »; Space gives the hand back at ×1 on the
spot), « Me demander » with the gear in the Sac (the alert proposes the
gesture), a freeze under the feet without crampons (« Le sol gèle ·
chausser les crampons ? »). Events: `geste`, `blocage`, `gel`. Bilan
grandeur « Matériel (US-34) » (`StoredBilan::materiel`, absent in bilans
stored before). Details in [`materiel.md`](materiel.md).

## US-36: refuges in the step

The route profile (D32-16) adds the refuges within 30 m of the route, one
entry per passage, with their type; their state (open, closed, unverified)
is evaluated in the 1 s step at the simulated date and time
(`refuges-saisons.v1.json`, 7 h – 21 h). Policies: « Remplir au refuge »
(open, water < 75 % of the capacity, 2 min + 20 s per container, no detour),
« Se ravitailler » (articles « au refuge » planned for this refuge or the
first open one, + 8 min, once per passage), alerts « Refuge : ouverture non
vérifiée · se ravitailler ? » and « Refuge fermé · achats prévus
impossibles »; « Me demander » turns each opportunity into an alert. By hand,
the card (no key, Échap ignores), the stop's progress bar (Space pauses, a
direction key interrupts: water kept, purchases not made). Stops are
immobile, counted in the total time. Bilan: Hydratation refills by place,
« Ravitaillement au refuge », the refuge events, unused refuges
(`StoredBilan::refuges`, read as `None` from older bilans). See
[`refuges.md`](refuges.md).
