# Ravitaillement aux refuges (US-36)

Fill the flasks and, in an open guarded refuge, take carbohydrates, in
addition to the 45 OSM sources of US-29. No refuge of the area carries
`drinking_water=yes` in OSM, so the US-29 rule « refuges if
`drinking_water=yes` » produced no water point: US-36 replaces it with rules
per US-20 type, sourced guarding seasons and service hours. The tag is still
read by the US-29 extract if a contributor adds it one day, but the opening
state prevails (D36-9).

No new physiological constant: the water follows US-29 (containers,
`carried_kg`), the carbohydrates the US-28 absorption (15 min delay,
availability caps). Radius, stops, the 75 % threshold and the hours are
named designer hypotheses in `modele-physio.v1.json`, section `refuges`
(`notes.refuges_*`).

Code: `crates/pyren3d-terrain/src/ravitaillement/` (pure, native tests),
the run's step `sortie/sim/refuges.rs`, the viewer
`crates/pyren3d-viewer/src/app_ravitaillement.rs`.

## Rules per US-20 type (D36-1)

| Type | Water | Food | Conditions |
| --- | --- | --- | --- |
| Refuge gardé | yes | « au refuge » articles of the Sac | in season and 7 h – 21 h, simulated date and time |
| Gîte | yes | yes | same, its own season line |
| Refuge non gardé, cabane | no; pointer to a US-29 point ≤ 100 m (« Source à 60 m · potabilité non garantie ») | no | all year |
| Guarded, closed or out of hours | no | no | « Fermé · gardé … » / « Hors horaires · ouvre à 7 h » |

## Seasons: `refuges-saisons.v1.json` (D36-2)

Embedded verbatim (`ravitaillement/refuges-saisons.v1.json`, `include_str!`).
Every line cites its official source and its consultation date; nothing is
invented. A native test checks it parses and that every `osm_id` exists in
`assets/refuges.geojson` (and every guarded refuge / gîte of the extract has
a line or is listed under `non_verifies`).

| Refuge | Rule | Source (consulted 12 Dec 2026) |
| --- | --- | --- |
| Refugio de la Renclusa | `toute_annee` | renclusa.com, FAM |
| Refugio Cap de Llauset | `toute_annee` | FAM, refugiodellauset.es |
| Refuge du Portillon | `periodes` 2026-05-14 → 2026-10-18 (inclusive), years covered [2026] | refugeduportillon.ffcam.fr |
| Refuge de Vénasque | `enveloppe_approx` 06-01 → 10-15 (« selon conditions ») | refugedevenasque.ffcam.fr |
| Refugi dera Artiga de Lin | none (`non_verifies`) | artigadelin.com publishes no period |

States (`saisons::Etat`, at the Europe/Paris wall clock of the simulated
second):

* `toute_annee`: in season every day;
* `periodes`: inside a period → in season; a covered year outside every
  period → « Fermé · gardé du 14 mai au 18 octobre 2026 »; a year not
  covered (2027) → « Ouverture non vérifiée »;
* `enveloppe_approx`: inside the envelope (any year) → « Ouverture non
  vérifiée », never « ouvert »; outside → « Fermé · gardé de début juin à fin
  septembre/début octobre (selon conditions) »;
* no line → « Ouverture non vérifiée » (treated like a source without a
  potability tag);
* in season: « Gardé · ouvert jusqu'à 21 h » from 7:00:00 to 20:59:59,
  « Hors horaires · ouvre à 7 h » from 21:00:00 (D36-3; the file carries the
  same hypothesis, a test checks they agree). An unverified refuge has no
  hours (its opening is unknown).

In December 2026: Renclusa and Llauset open 7 – 21 h, Portillon and Vénasque
closed, Artiga de Lin « Ouverture non vérifiée ».

Determinism: the state depends only on the simulated date and time and on
this versioned file; its version is part of the « entrées identiques » of
the ghost (US-32), like the weather scenario version. The card shows the
source: « saison : refuges-saisons.v1.json · source : Refugio de la Renclusa
(site officiel), consulté le 12 déc. 2026 ».

## By hand (Trail Réaliste)

* Radius 30 m around the OSM point (the extract stores the node, or the
  centre of the building); the proposal disappears beyond 40 m (hysteresis,
  D36-4). Markers within 500 m, Réaliste only: the US-20 pictogram and a cyan
  « eau » dot when open.
* The card (glass, top centre under the pill, `#rv-host`): name, type, state
  pill, distance, service hours hypothesis and season source, water bar
  (« 0,2 L sur 1,0 L · 2 contenants à remplir »), the « au refuge » articles
  planned here with their mode, energy and fluid balance; buttons « Remplir
  l'eau · 2 min 40 », « Eau et ravitaillement · 10 min 40 », « Ignorer »
  (Échap). Not a pause, not a lock: leaving the radius closes it. Mouse, Tab
  and Entrée; no new key.
* Unverified: the same card with « Ouverture non vérifiée · vous pouvez vous
  ravitailler quand même » (amber pill). Closed / out of hours: an
  information pill only. Non-guarded / cabane: « ni eau ni nourriture
  garanties » and the US-29 point within 100 m (distance, potability).
* Stop (D36-5): 120 s access + 20 s per container to fill (the US-32 value,
  `hydratation.remplissage_s_par_contenant`, not copied), + 480 s for the
  resupply. Immobile (`Realiste::standing_still`), in the total time, not in
  the moving time. A progress bar replaces the card; Space pauses (the run's
  pause); a direction key interrupts it: each container is filled at the end
  of its 20 s (water poured is kept), the purchases are made at the very end
  (not made when interrupted).
* Once per passage in the radius: used or ignored, the proposal comes back
  only after leaving beyond 40 m. A run started inside a radius (« Départ :
  refuge gardé · eau disponible » in the Sac) offers nothing at « Prête » nor
  until the runner leaves; it reappears at the return of a loop.

## Resupply effects

« consommé sur place »: the portions enter the US-28 gut pool at once
(counted with the other intakes, « apports par article »); « emporté »: the
article joins the run's stock with its mass (`carried_kg`) and is eaten by
hand or by the plan later. The ghost works on a copy: the Sac is never
consumed (US-32).

## Autoplay (US-32) and ghost (D36-7, D36-8)

The route profile (D32-16) lists the refuges within 30 m of the route, one
entry per passage (30 m in, 40 m out), at its nearest metre — no detour —,
with their type (`RouteProfile::enrich_refuges`). Their state is computed in
the step at the simulated second: a refuge closes at 21:00:00 during a run,
identically at ×1, ×50 and in the ghost.

| Domain | Automatique | Pause on alert |
| --- | --- | --- |
| Remplir au refuge | open, water left < 75 % of the capacity: full refill, 2 min + 20 s per container | unverified: « Refuge : ouverture non vérifiée · se ravitailler ? » |
| Se ravitailler | « au refuge » articles for this refuge or « premier refuge gardé ouvert »: + 8 min, once per refuge per passage | closed where purchases were planned: « Refuge fermé · achats prévus impossibles » |

« Me demander »: each opportunity is an alert (« Refuge ouvert · remplir et
se ravitailler ? »). The ghost gives the default resolution (nothing taken)
and lists « 1:10 · Refugi dera Artiga de Lin · ouverture non vérifiée · non
utilisé » and « 2:05 · Refuge de Vénasque fermé · achats prévus non faits ».
Its stops are immobile timestamped `<trkpt>` (one per simulated second, like
every second of a ghost); the GPX description adds nothing from the profile.

## Counters and bilans (D36-9)

* Sac, Eau: « Points d'eau sur l'itinéraire : 3 · 2 sources, 1 refuge », then
  « dont 1 source « potabilité non garantie » · 1 refuge à ouverture non
  vérifiée »; a refuge closed at the estimated passage (start + US-27
  estimate spread along the route) is not counted and listed apart
  (« Refuge de Vénasque : fermé à 16 h 10 »).
* Bilan, Hydratation: « 2 remplissages · source à 1:12 · Refugio de la
  Renclusa à 2:05 (2 min 40) » and « à proximité, non utilisés » with the
  refuges. Alimentation: « Ravitaillement au refuge : 1 · 60 g · Refugio de la
  Renclusa à 2:05 (8 min) ». Events « Refuge · eau », « Refuge ·
  ravitaillement », « Refuge fermé », « Ouverture non vérifiée ». Totals equal
  the sum of the events (`bilan::RefugesBilan`, stored with the bilan).
* Ghost mini-summary: the Déshydratation line mentions « remplissage au
  refuge : … à 2:05 »; refuge alerts listed with their time.
* Découvrir (US-27): the filter « Point d'eau sur le parcours » counts the
  refuges open at the estimated passage; badge « Ravitaillement possible :
  Refugio de la Renclusa ».
* Sac hourly band (US-35): the guarded refuges are stops of the plan.

## « Au refuge » in the Sac (choice 36.1 C)

Sub-section of the Alimentation column: name, carbohydrates per portion,
type (glucose / glucose + fructose), mass, quantity, mode (« consommé sur
place » / « emporté ») and target (a guarded refuge or gîte, or « premier
refuge gardé ouvert »). « + Ajouter au refuge… » offers « Personnalisé »
(blank, nothing filled in), the Sac's own articles (their typed values
copied) and the « Catalogue » group: since US-38 it lists the Alimentation
entries of the catalogue of real products
(`crates/pyren3d-viewer/donnees/catalogue-equipements.v1.json`, fetched at
runtime; verified entries only, not retired, decision 38.2 A; see
[`catalogue.md`](catalogue.md)), a choice copying its values (name,
carbohydrates, type — `non_precise` read as glucose only —, mass). The
interim empty hook `catalogue-aliments.v1.json` of US-36 is removed; the
picker hides the group while the catalogue is not loaded. Stored under its
own local key `pyren3d.sac.au_refuge.v1` and the
nullable column `public.sac.au_refuge` (migration
`supabase/migrations/20261212120000_au_refuge.sql`, additive and idempotent,
owner-only RLS of `public.sac`, nothing granted to `anon`); an account whose
table predates it keeps the articles on this device with a discreet message.

## Hooks

* `pyren3dRefugeInfo()`: seasons file, sites, near refuge (state, pill,
  distance, handled, departure), card kind / text / buttons, stop, water,
  intake, carried mass, the route's refuges, the refuge events, unused.
* `pyren3dRefugeSet({ teleport: { refuge, distanceM }, time:
  "2026-12-12T20:59", action: "water" | "supply" | "ignore" | "interrupt" })`
  — `time` sets the simulated time of a started run, else the start of the
  next one (`null` clears).
* `pyren3dSacSet({ auRefuge: [...], auRefugePreset: "perso" | "sac:0" |
  "cat:<id>" })`, `pyren3dSacInfo().auRefuge`, `.routeWaterLines`,
  `.refugeDepart`.
