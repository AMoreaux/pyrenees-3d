# Destination au clic et panneau d'actions de sortie (US-37)

Trail · Réaliste only: a click on the terrain poses a provisional pin, the
preview card shows the route and the arrival time, « Aller ici » makes the
runner go there by itself; a rail of buttons and an effort slider give a
mouse to the existing gestures. No new key, no physiological constant.
Rejeu and Course libre keep the US-22 clicks.

PO decisions: **37.1 A** (off trail = straight line draped on the DEM from
the nearest graph points, ≤ 1 km, with slope / water / glacier / DEM
checks) and **37.2 A** (the guidance *is* a US-32 autoplay: multipliers,
automatic management, alerts, US-24 rule 32.2; « Aller ici » from the
manual or « Prête » runs at ×1, during an autoplay it keeps ×m).

## Code map

| File | Role |
| --- | --- |
| `pyren3d-terrain/src/destination/click.rs` | click vs drag (5 px, left button alone, Ctrl / Alt / Méta, a second button, inertia stopped, HUD hidden), priority order of § 1.1, cursors |
| `.../destination/router.rs` | pin rule (lake → nearest valid point ≤ 50 m, slope > 50°, refusals), A* on the US-19 graph (oriented US-25 time at the zone, heuristic distance / 5 m/s), off-trail approaches, gear avoidance and « Aller au plus près », « Autre chemin » (×2) |
| `.../destination/eta.rs` | « ≈ » piece speeds (same engine as US-27) and the instant simulation (`EtaRun`, the run's own `Sortie::step`, ghost rules) |
| `.../destination/guide.rs` | stops and waypoints, priority destination > US-27 > track, cancel, take-back, bilan records (`DestBilan`) |
| `.../destination/actions.rs` | effort slider (Z1–Z5 + Relance), rail buttons, states and reasons |
| `.../destination/ui.rs` | markup: preview card, destination line, « Manuel \| Autoplay », slider, rail |
| `.../sortie/sim.rs` | `follow_route`, `relance`, `drink_by_hand` / `eat_by_hand` / `layer_by_hand`, `suggested_layer`, `cancel_stop`, off-trail `m_tech` of a route |
| `pyren3d-viewer/src/app_destination.rs` | click, pins (DOM, 50 % behind a ridge), route ribbon (US-19 segments: one buffer, casing + line = 2 draw calls), card, rail, choice view, hooks |
| `pyren3d-viewer/destination.css` | glass style |

## Rules

- **Click** (D37-1/2): ≤ `destination.seuil_clic_px` (5) between press and
  release, left button only; Maj allowed. HUD, open card (first click only
  closes it), player (selection), summit / refuge / photo (their card, with
  « Aller ici » and the time), water point within 500 m, active pin (its
  card: « Annuler la destination », « Retirer cette étape »), track, trail
  (the pin is hooked onto the way), terrain, sky (« Hors de la zone
  couverte »).
- **Route**: a runner or pin within 8 m of a trail (US-22) is snapped to the
  nearest graph point (25 m pieces). Off trail: draped line every 1 m to the
  nearest point of the 8 nearest edges within 1 km (`candidats`,
  `rayon_hors_sentier_m`) plus the direct line when both ends are off trail
  ≤ 1 km apart; each checked (slope over 25 m ≤ 50°, no `natural=water`,
  gear US-34, DEM). Off-trail cost `m_tech_hors_sentier` = 1,25 + surface
  malus, the same value in the estimate and in the autoplay
  (`RouteProfile::off_trail_m_tech`).
- **Gear**: edges and approaches asking gear absent from the Sac are
  excluded. The need reads the weather of the departure (`need_now`: the
  larger of the dry need and the need with the weather the run reads
  before its first step — the run's own `wx_now` once started), so a névé
  already frozen asks crampons like the run will; every edge is sampled
  every 5 m once per graph (névés and θ come from the DEM, not from the
  edge surface), only the points that may ask gear under some weather are
  kept (`may_ask_gear`), and the needs are recomputed from them when the
  freezing / wet / fresh-snow pattern (every 25 m of altitude) changes; « Évite le glacier (pas de crampons) · +25 min » when a faster
  route needed it; no route → the free route shown, « Aller ici » disabled
  with « Crampons requis sur 1,2 km · absents du Sac », « Aller au plus
  près » up to the last reachable point.
- **ETA**: « ≈ » = sum of the weights (moving time at the zone); then the
  simulated total (current state, Automatique, each alert = Space), time
  sliced at ≈ 6 ms per frame; recomputed every `recalcul_eta_s` (60 s)
  simulated during the guidance and after an action or a zone change.
  When the simulation stops short (a US-34 refusal after a change en
  route, the 24 h limit, …), the card keeps the « ≈ » and says why:
  « La simulation s’arrête : <alerte du fantôme>, à 11:21 » (`EtaStop`).
- **Guidance**: the profile becomes the run's route (D32-16, from the
  runner, no teleport). Waypoints (≤ `etapes_max` 10): pill « Étape 1
  atteinte · … », no pause; arrival only at the last stop (US-32 rule, the
  automatic refill of the step first). A direction key takes the hand at
  ×1, the destination is kept (« Destination gardée · Autoplay ou Y pour y
  retourner »), Y / Autoplay recomputes from the runner. × cancels (never
  Échap): back to the US-27 itinerary or the track (raccrochage 30 m), else
  pause « Destination annulée · … ». « Revenir au départ »: « Même chemin »
  and « Autre chemin » (edges travelled ×`penalite_deja_parcouru` 2).
- **Choice view**: orbit `vue_choix_hauteur_m` 1 500 m above the runner,
  `vue_choix_inclinaison_deg` 40°, 1,2 s (0,4 s reduced motion), US-16
  gestures, run paused, resumed 0,5 s after the return (Échap, « Retour au
  coureur », « Aller ici »).
- **Panel**: slider and J / K drive the same zone by hand; in the autoplay
  J / K drive « Temps » and the slider the zone; J / K drawn next to the
  piloted control, 300 ms accent. Relance locked until the Souffle empties
  (« Souffle vide · retour en Z3 »), grey « Souffle en recharge (18 %) »
  under the US-25 release share. Rail: Boire (loss since the last drink, ≥
  `actions.boire_min_ml` 100 ml, whole 150 ml gorgées), Manger ▾,
  Vêtement ▾ (30 s; without a suggestion « arrêt 30 s · choisir dans la
  liste » while a layer can change, else disabled « Aucune couche à
  changer »), Crampons / Piolet / Bâtons (US-34 durations, « Pas
  dans le Sac »), Ravitailler (refuge in the US-36 radius, else « Remplir ·
  source » ≤ 15 m, else « Source à 140 m » — a click pins the source with
  « Aller remplir · 3 min »). One stop at a time (« Action en cours »),
  progress in the button, a click on it then « Annuler ». ▾ lists pause the
  autoplay beyond ×1.
- **Bilan**: header « Vers A → B », per destination estimate at « Aller
  ici » vs total realised and gap, waypoints, cancellations, panel gestures
  « (manuel) »; `StoredBilan.destination` (serde default).
- **US-24**: nothing broadcast, packet unchanged.

## Hooks

`pyren3dDestInfo()`, `pyren3dActionsInfo()`, `pyren3dDestClick(lon, lat)`,
`pyren3dDestGo()`, `pyren3dDestAddStep()`, `pyren3dDestCancel()`,
`pyren3dActionPress(name)`, `pyren3dDestSet({ click, screen, pinWater, go,
nearest, step, cancel, close, choose, back, effort, action, list, item,
confirm })`, `pyren3dPeakScreen(name)` (→ `[x, y]` CSS px of a visible
summit label, or `null`, for real mouse clicks). `pyren3dDestInfo().pin.route`
carries `simulationStop` (alert, time, distance, `text`); its top-level `needsMs` is
the edge-need sampling time.

## Deviations and limits

See the PR report; main ones: routing runs synchronously on the main thread
(no Worker, measured ≈ 30–90 ms on the reference graph in headless
software rendering), the preview always routes from the runner, dashes of
the off-trail part are drawn with the US-19 dash shader, the router reads
the weather of the departure only (a freeze forecast later en route still
stops the simulation, with its reason on the card), the first routing
samples every edge once (≈ 0,5 s in headless software rendering),
« Annuler » a refill keeps the water poured.
