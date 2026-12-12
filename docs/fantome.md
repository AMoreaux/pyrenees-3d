# Fantôme GPX (US-32, décision PO 32.3)

A ghost is the run the engine predicts for a preparation (profile, Sac,
weather, target zone, start time). It is loaded on a GPS watch as a virtual
partner, shared, or re-imported as a track to follow. It is never treated as
a real run. Nothing is stored in the account (6.6): the export is a
downloaded file.

Two sources, one format: the instant simulation before leaving
(« Générer un fantôme (GPX) ») and the played run, from the bilan
(« Exporter le fantôme (GPX) »).

## Code map

| Part | Where |
| --- | --- |
| Time-sliceable run, trkpts, summary (four figures, slope classes, alerts, vigilance) | `crates/pyren3d-terrain/src/fantome/generate.rs` |
| GPX 1.1 writer (dedicated, not the `gpx` crate) | `fantome/gpx_out.rs` |
| Europe/Paris civil time without a tz database (EU rule) | `fantome/tz.rs` |
| Re-import detection M1–M4 | `fantome/detect.rs`, `gpx.rs` (`parse_gpx_with_marks`) |
| Ghost tracks: badge, duplicates by class, fingerprint, sync exclusion | `fantome/tracks.rs` |
| Popover markup, entry points (Découvrir card, Sac) | `fantome/ui.rs` |
| Frame loop (popover state, debounce, time slicing, download) | `crates/pyren3d-viewer/src/app_sortie.rs` |

## Instant simulation (D32-15 … D32-19)

- Entry points: the third action of each Découvrir card (« Générer un
  fantôme (GPX) », after « Voir » and « Partir en Réaliste »), and the Sac's
  secondary button left of « Partir en Réaliste » (route: the US-27 route of
  « Partir en Réaliste » or in focus in Découvrir, else the active track;
  nothing: disabled with « Choisissez un itinéraire (Découvrir) ou une trace
  (T) »). No key: Tab reaches the buttons.
- Same engine, same step: `GhostRun` wraps a `Sortie` in `Setup { ghost:
  true, gestion: Auto }` and calls `Sortie::step(Motion::Route)`, the very
  step of the autoplay ×1. Each alert is listed with its simulated time and
  resolved like Space (continue without the action). « Me demander » is
  ignored (« Gestion : automatique (fantôme) »).
- Same profile: the shared route profile (`sortie/route.rs`, D32-16), built
  once per route and cached; the autoplay reads the same one.
- The ghost runs on its own `Realiste` built from the profile and a snapshot
  of the Sac: it consumes nothing and changes neither the camera, the scene,
  the US-18 time, « Prête » nor the last bilan (`the_ghost_consumes_nothing`).
- No profile: the profile form opens; « Enregistrer » resumes the
  generation, « Annuler » produces nothing. No Tobler ghost.
- Partial: off the DEM or a gap between parts beyond 500 m (a gap ≤ 500 m is
  a straight draped link), or beyond 24 h simulated: « Partiel », in the
  summary, the names (« (partiel) ») and the description.
- Weather: « Du jour » (the cached Open-Meteo forecast, hour by hour, no new
  call) or a scenario; start date / time in Europe/Paris (scene time at the
  minute with today's weather, the scenario's own hour otherwise), bounded to
  the cached forecast window (« Hors de la fenêtre de prévision » beyond);
  zone Z1–Z5. A change recomputes after a 150 ms debounce; « Calcul du
  fantôme… » beyond 300 ms; « Préparation du parcours… » while live weather
  is not resolved yet.

**Execution (deviation).** The page asks for a dedicated Web Worker. Adding a
Trunk worker target (`data-type="worker"`, a second wasm entry point) would
change the build pipeline (index.html assets, `trunk build --release`, the
Vercel build script that cannot be touched), so the same deterministic Rust
simulation runs **time-sliced on the main thread**: `GhostRun::run(n)` is
called each animation frame for at most ~8 ms, then yields. The state is
plain data, so the same API can move to a Worker later.

**Cost.** `ghost_step_cost` (native): 13 559 steps in 91 ms in release
(0,0067 ms/step), 0,011 ms/step in debug. In the browser (headless Chrome,
SwiftShader, wasm release), the popover measured 0,010–0,017 ms/step for the
620 steps of the « Ibón de Renclusa » route. A 4 h ghost (14 400 steps) is
therefore ≈ 100–250 ms of simulation spread over frames, within the 430 ms
budget (0,03 ms/step). The reference Iris Xe machine was not available.

## Mini-summary (D32-27)

Glass popover 568 × 492, anchored to its button (left of it when room, else
under), a dialog with a focus trap, focus on « Télécharger le GPX », Échap
closes and returns the focus. Header « Fantôme · nom » with the « Simulation »
badge and the line « N pas de 1 s · Sac : … · gestion automatique »; four
figures (total with moving, pace with km/h, mean HR with max and target zone,
distance with D+ / D−); pace by slope class (≥ +5 %, between, ≤ −5 % on the
slope smoothed over 25 m; « — » without distance; the sums equal the totals,
`slope_classes_cover_up_flat_down`); alerts (accent triangle, « Voir les N
alertes » beyond four; the 45 min reminders are one line « Aucun plan
d'apport · 0 g ingéré · 3 rappels » but count one per pause); the four
vigilance lines (reserves, dehydration, cold / heat, sunset; green / amber /
accent); Préparation (weather menu with the values at the start and the
Open-Meteo credit, start, zone); the switch « Inclure la FC cible (extension
GPX) », off at each opening, never remembered (6.3); the footer « Fichier
marqué « [Fantôme Pyrénées 3D] » · type virtual_trail · 14 401 points ·
3,4 Mo », « Téléchargé sur cet ordinateur · rien n'est enregistré dans votre
compte », « Annuler », « Télécharger le GPX ».

From the bilan the same window opens without the Allure, Alertes and
Préparation blocks (« Sortie jouée » badge): HR switch, start date and time
(changing it only shifts the timestamps; the description says « horodatage
décalé ; simulation jouée avec un départ à 9 h 30 »), download.

## GPX format (D32-20, D32-22, D32-23, D32-28)

UTF-8 without BOM, `application/gpx+xml`, a local Blob (no network, nothing
in Supabase, Realtime or `localStorage`). ASCII file name
`fantome-<slug>-<AAAA-MM-JJ>-<HHMM>.gpx` (accents and apostrophes removed,
≤ 80 characters; `sortie-libre` without a route). One `<trkseg>`, one
`<trkpt>` per simulated second, stops included (count = total seconds + 1),
`lat` / `lon` to 6 decimals, `<ele>` the DEM height to 0,1 m, `<time>` in
UTC with `Z` after the Europe/Paris conversion (EU rule: summer time from the
last Sunday of March to the last Sunday of October at 01:00 UTC; 11 déc. 2026
9 h 30 → `2026-12-11T08:30:00Z`, 1er juil. 2027 9 h 30 →
`2027-07-01T07:30:00Z`, a 4 h ghost from 28 mars 2027 1 h 00 has strictly
increasing 1 s times). Exact marking: `creator` « Pyrénées 3D — fantôme
simulé », both names « [Fantôme Pyrénées 3D] … » (« Sortie libre · 11 déc.
2026 » without a route, « (partiel) »), the fixed sentences of the
description in order (no profile value: `the_file_carries_no_profile_value`),
keywords « fantôme, simulation, Pyrénées 3D », `<p3d:fantome>` in
`urn:pyrenees3d:gpx:fantome:1` (`mode`, `modele`, `zone`, `meteo`),
`<src>` « Simulation Pyrénées 3D — aucune mesure GPS », `<type>virtual_trail</type>`.
The model revision « rév. » is the first 7 hex digits of FNV-1a 64 of
`modele-physio.v1.json` (`Params::revision()`).

HR off: no `xmlns:gpxtpx`, no Garmin `schemaLocation` pair, no
`<extensions>` in the points. HR on: TrackPointExtension v1, only `hr`
(integer 1–255).

Sample (2 points, HR on):

```xml
<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="Pyrénées 3D — fantôme simulé"
  xmlns="http://www.topografix.com/GPX/1/1"
  xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"
  xmlns:gpxtpx="http://www.garmin.com/xmlschemas/TrackPointExtension/v1"
  xmlns:p3d="urn:pyrenees3d:gpx:fantome:1"
  xsi:schemaLocation="http://www.topografix.com/GPX/1/1 http://www.topografix.com/GPX/1/1/gpx.xsd http://www.garmin.com/xmlschemas/TrackPointExtension/v1 http://www.garmin.com/xmlschemas/TrackPointExtensionv1.xsd">
  <metadata>
    <name>[Fantôme Pyrénées 3D] Boucle du Forau d'Aiguallut</name>
    <desc>Trace simulée par Pyrénées 3D, pas une sortie réelle. Mode : simulation instantanée (sans rendu). Départ : 11 déc. 2026, 9 h 30 (Europe/Paris). Profil : profil du compte (modifié le 9 déc. 2026), valeurs non incluses. Météo : du jour, prévision Open-Meteo (Données météo : Open-Meteo.com, CC BY 4.0). Zone d'effort cible : Z2 (FC). Gestion : automatique ; 1 alerte non résolue (source sans tag de potabilité, non utilisée). Modèle : modele-physio.v1.json, rév. 7f3c2a1. FC : FC du modèle incluse (gpxtpx:hr), estimation, pas une mesure.</desc>
    <time>2026-12-11T18:52:07Z</time>
    <keywords>fantôme, simulation, Pyrénées 3D</keywords>
    <extensions>
      <p3d:fantome>
        <p3d:mode>instantane</p3d:mode>
        <p3d:modele>physio-v1 7f3c2a1</p3d:modele>
        <p3d:zone>Z2</p3d:zone>
        <p3d:meteo>du_jour</p3d:meteo>
      </p3d:fantome>
    </extensions>
  </metadata>
  <trk>
    <name>[Fantôme Pyrénées 3D] Boucle du Forau d'Aiguallut</name>
    <desc>Trace simulée par Pyrénées 3D, pas une sortie réelle. Zone cible Z2, météo du jour, modèle physio v1 (rév. 7f3c2a1).</desc>
    <src>Simulation Pyrénées 3D — aucune mesure GPS</src>
    <type>virtual_trail</type>
    <trkseg>
      <trkpt lat="42.648500" lon="0.644100">
        <ele>2021.4</ele>
        <time>2026-12-11T08:30:00Z</time>
        <extensions><gpxtpx:TrackPointExtension><gpxtpx:hr>96</gpxtpx:hr></gpxtpx:TrackPointExtension></extensions>
      </trkpt>
      <trkpt lat="42.648507" lon="0.644105">
        <ele>2021.5</ele>
        <time>2026-12-11T08:30:01Z</time>
        <extensions><gpxtpx:TrackPointExtension><gpxtpx:hr>98</gpxtpx:hr></gpxtpx:TrackPointExtension></extensions>
      </trkpt>
    </trkseg>
  </trk>
</gpx>
```

The spec's 3-point sample is reproduced byte for byte by a test
(`spec_sample_is_reproduced_byte_for_byte`). Validation: `xmllint` is not
installed and the XSDs (`gpx.xsd`, `TrackPointExtensionv1.xsd`) cannot be
downloaded offline, so the automatic test is structural
(`well_formed_gpx_1_1_in_xsd_order`): roxmltree parse, GPX 1.1 namespace and
version, the XSD order of `metadata`, `trk` and `trkpt` children, `hr` in the
Garmin namespace, 1 ≤ hr ≤ 255, and a re-parse by the US-11 importer.

Escaping: names and texts escape `&`, `<`, `>`; attribute values all five
(`&`, `<`, `>`, `"`, `'`). Text keeps `'` and `"` literal so the sample's
`d'Aiguallut` stays byte-identical (a deviation from the letter of D32-28,
equivalent XML).

## Watches, COROS and file size

The Designer noted « limite de points des montres (Coros d'Antoine) à
vérifier ». What was found (orchestrator, 11 déc. 2026; **non vérifié sur une
vraie montre Coros**):

- COROS Help Center, « Downloading and Syncing Routes » (updated 23 Nov 2026):
  routes ≤ 2 000 km, files ≤ 100 MB, fewer than 200 waypoints; GPX files are
  imported through the COROS app, which converts them to a route.
- COROS's official answer on r/Coros (2024): up to 200 checkpoints; many
  waypoints slow the watch. No published cap on the number of `<trkpt>`.
- Third-party guides suggest ~1 000 points as a « safe target » for
  COROS / Suunto courses (unofficial).

Decision for v1: the spec's 1 Hz `<trkpt>` is kept (criterion « count =
total s + 1 »), **zero** `<wpt>` / route points are written (well under 200
waypoints), and the footer shows the point count and the size before the
download. Measured by `sizes_of_long_ghosts`:

| Ghost | Points | Size |
| --- | --- | --- |
| 4 h, HR off | 14 401 | 1 844 980 bytes (1,8 Mo) |
| 4 h, HR on | 14 401 | 3 530 154 bytes (3,4 Mo) |
| 24 h, HR on (one-line points) | 86 401 | 18 232 520 bytes (17,4 Mo) |

So a 24 h ghost stays under `MAX_GPX_POINTS` (100 000) and `MAX_GPX_BYTES`
(20 MB): it re-imports in US-11; every size is far below COROS's 100 MB.
The page's « de l'ordre de 1,5 Mo » for 4 h with HR does not hold for the
sample layout (≈ 247 bytes per point with HR); the brief's « 4 h with HR
< 2 MB » target is therefore not met (3,4 Mo). When the indented layout could
exceed 20 MB, each `<trkpt>` is written on one line (same elements, same
order).

## Re-import: detection and labelling (D32-24, D32-25)

A track is a ghost when one marker is present, compared after NFC
normalisation, case and accents ignored: M1 `creator` starts with
« Pyrénées 3D » and contains « fantôme »; M2 `<trk><type>` is
`virtual_trail`; M3 `<metadata><name>` or `<trk><name>` starts with
« [Fantôme Pyrénées 3D] »; M4 the text contains
`urn:pyrenees3d:gpx:fantome:1` (string search on the original text: the
`gpx` reader exposes no extensions). M1, M4 and M3 on the metadata apply to
every `<trk>`; M2 and M3 on a `<trk>` only to it. Each marker alone is
tested, with accents stripped and case changed.

- `StoredTrack::ghost` (serde default false) and `fingerprint`.
- Badge « Fantôme » (neutral pill, dashed border) after the name in the
  Traces list (tooltip « Fantôme · nom · 7,4 km · D+ 390 m »), in the card
  where it replaces the altitude-source pill, with « Durée simulée »; in the
  Trail dock (Rejeu track menu and a badge). **Not done:** the dashed ribbon
  12 / 6 (occlusion 2 / 6) and the dashed D / A rings — the track ribbon
  shader has no dash support (only the trails pipeline has); adding it is a
  renderer refactor. The 3D hover tooltip on tracks does not exist yet
  (README: « come later »).
- Excluded from « Comparer à cette trace » (candidates and the comparison
  itself) and from any calibration.
- Duplicates: the same file (fingerprint) is refused with « Cette trace est
  déjà dans la liste »; « départ à moins de 2 min, distance à 5 % près »
  only within a class (a note « Doublon probable de « … » »). This rule did
  not exist in the app before US-32; it is added minimally for these
  criteria.
- Local only: a ghost is imported `Local` even when signed in, is never
  pushed to `tracks`, and is excluded from the « Synchroniser (N) » offer and
  from every sync plan. `gpxtpx:hr` is never read or shown.
- A re-imported ghost can be the autoplay's track (its geometry only) and
  plays in the US-22 Rejeu (timed track: its pace is the planned one, the
  sun at its start).

## Determinism (criteria 4, 5, 6)

Same profile, Sac, route, zone, start, « Automatique » and the same forecast
entry or scenario: the ghost and an autoplay ×1 whose alerts are resumed by
Space give the same trkpts (positions, heights, times, HR), aggregates,
simulation events and alerts; two generations give byte-identical
`<trkseg>`; the alerts listed equal the pauses on alert
(`ghost_equals_autoplay_x1_and_is_byte_identical_twice`). Conditions: same
wasm binary, no clock or random number in the engine (the generation time
only enters `<metadata><time>`), f64 only.

## US-34: gear

The ghost reads a copy of the Sac's « Matériel technique » and always the
« Automatique » policy (gestures at the last practicable point, 150 m /
300 m hysteresis): chausser writes 120 immobile `<trkpt>`, déchausser 60.
Missing gear stops it at the last practicable point: « Partiel », name
« (partiel) », alert « 2:41 · Bloqué · crampons requis (glacier 14°) ·
s'arrête à 6,1 km », and the mini-summary offers « Ajouter au Sac :
crampons, piolet » (opens the Sac). A freeze under the feet continues in
précarious progression (« 3:05 · Sol gelé sans crampons · 6 min en
progression précaire »). `<metadata><desc>` adds, after « Zone d'effort
cible », « Matériel : crampons, piolet, bâtons (1,8 kg). » or « Matériel :
aucun. » and, when stopped, « Bloqué : crampons requis (glacier 14°) à
6,1 km. »; `<p3d:fantome>` adds `<p3d:materiel>crampons,piolet,batons</p3d:materiel>`
(empty if none), ignored by the M4 detection. Writer entry points:
`write_gpx_with` / `description_with` (`GhostGear`); `write_gpx` without
gear keeps the US-32 output byte for byte. See [`materiel.md`](materiel.md).

## US-35: weather of the ghost

- The ghost reads the same hourly series as the run, frozen at the popover's
  opening (« Du jour »: the cached forecast at that moment; a scenario: its
  48 h series from the chosen start hour and date). Changing the hour, the
  date or the scenario recomputes (150 ms debounce). The « Météo » menu lists
  « Du jour » and the nine scenarios with their source day; with « Du jour »
  the start is bounded to now → +24 h (« Hors de la fenêtre de prévision »).
- Mini-summary: a fifth vigilance line « Météo : pluie 13 h – 15 h · gel dès
  17 h · au-delà de la prévision : non » (alert colour on a freeze, a storm
  or the horizon passed); the storm alert (live forecast only) is resolved
  by « continuer »: « 1:30 · Orage annoncé · continué ».
- Description: « Météo : du jour, prévision Open-Meteo émise le 11 déc. 2026
  à 8 h, évolution horaire (Données météo : Open-Meteo.com, CC BY 4.0). » or
  « Météo : scénario Pluie puis regel (journée du 23 oct. 2025), évolution
  horaire (…). », then « Au-delà de la prévision dès 21 h : conditions
  maintenues. » when the run went past the series. `<p3d:meteo>`: `du_jour`
  or `scenario:<id>` (`scenario:pluie-regel`); new `<p3d:prevision>` with the
  issue instant (UTC, the cache entry) for « Du jour ». The detection reads
  only the namespace and ignores them; still no profile value.
- Determinism inputs: the issue instant of the forecast or the scenario id
  and file version (`scenario:<id>:v2`).

## US-36: refuges

The ghost receives the refuges and a copy of the Sac's « au refuge » articles
(`GhostRun::with_refuges`; the Sac is never consumed). Automatic policies:
refill at an open refuge under 75 % of the water capacity, resupply where
planned; default resolutions listed with their time: « 1:10 · Refugio de la
Renclusa · ouverture non vérifiée · non utilisé », « 2:05 · Refuge de Vénasque
fermé · achats prévus non faits ». The Déshydratation line mentions the
refills at a refuge. Stops are immobile timestamped `<trkpt>`; the
description adds nothing from the profile. The version of
`refuges-saisons.v1.json` is part of the identical inputs.
