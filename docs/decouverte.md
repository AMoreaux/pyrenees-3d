# Découverte (US-27)

« Que puis-je faire en 3 h depuis ce refuge ? » Routes on the US-19 trail
graph from a refuge, a car park or the current position, filtered strictly
and sorted by one criterion (choice 6.7 A, no composite score), timed by the
US-25 engine from the runner's profile (middle of Z2, moving time) or, with
no profile, by the generic Tobler estimate, clearly marked.

Desktop only, like the other left panels. No history, no favourites
(6.6 A). Nothing is stored or sent: the estimate runs in the page, so a
visitor's profile never leaves the device, and nothing reaches the
multiplayer channel (US-24).

## Code map

| Part | File |
| --- | --- |
| Starts and destinations (refuges, summits, cols, car parks, lakes) | `crates/pyren3d-terrain/src/discover/places.rs` |
| Trail graph, 25 m height profile, technicity, anchoring, shortest paths | `discover/graph.rs` |
| Graph with its places anchored, the starts | `discover/network.rs` |
| Aller simple, aller-retour, boucle; metrics, time, filters, sorts | `discover/routes.rs` |
| Panel markup and French texts | `discover/ui.rs` |
| Frame loop: network, routes, highlight, markers, actions, info | `crates/pyren3d-viewer/src/app_discover.rs` |
| Page: pill, panel events, markers, hooks, extract fetch | `crates/pyren3d-viewer/src/discover.rs`, `discover.css` |
| Routes drawn in the accent (even with « Sentiers » hidden) | `trails_gpu.rs` (two more instance buffers) |
| « Découvrir » on a refuge row of the search | `overlay.rs`, `search.css` |
| « Partir en Réaliste » entry point | `app_trail.rs` (`trail_start_realiste_at`) |
| Cols, car parks and lakes extract | `tools/extract_discover_places.py` → `assets/discover-places.geojson` |

## Data

| Start / destination | Source |
| --- | --- |
| Refuges | US-20 `assets/refuges.geojson` (start and destination) |
| Summits | peaks catalogue `data/peaks.geojson` (destination) |
| Cols | OSM `natural=saddle` or `mountain_pass=yes` nodes with a name (destination) |
| Car parks | OSM `amenity=parking` (start); unnamed ones read « Parking · près de <nearest named refuge, lake or col within 3 km> » |
| Lakes | OSM named `natural=water` (lake, reservoir, pond, lagoon, basin; no rivers), outer ring simplified at 6 m (destination, anchored on the nearest trail of the shore) |
| Current position | the runner (Trail), the walker (Au sol), else the point at the centre of the view |

The extract (75 cols, 88 car parks, 83 lakes, 74 KB) is built from the same
raw OSM `/api/0.6/map` downloads as the trails (US-19) and the areas
(US-21):

```sh
python3 tools/extract_discover_places.py osmmap/ \
    crates/pyren3d-viewer/assets/discover-places.geojson
```

It is fetched the first time the panel opens. Credit: « © les contributeurs
OpenStreetMap » at the foot of the list.

## Graph

- Ways of `trails.geojson` except `highway=via_ferrata`.
- Nodes where ways meet: a way's ends, and any vertex two ways share (or one
  way visits twice). OSM ways share their junction nodes, so equal
  coordinates (to the centimetre) are the same node.
- Each edge keeps its geometry and a height profile at a uniform step of at
  most 25 m along the path (the US-25 « segments US-19, pas de 25 m »),
  heights from the DEM tiles loaded when the network is built (the whole
  GLO-30 base, and the MDT05 tiles already there), and `m_tech` per piece:
  the sac_scale factor of the way plus the surface malus under the middle of
  the piece (glacier, scree, bare rock from the OSM areas), the same table
  and the same reading as the Réaliste.
- Places are anchored on the nearest profile point of an edge, which is
  split there: refuges and car parks within 300 m, summits and cols within
  150 m, lakes with a shore within 150 m; the current position within 500 m.
  The route starts and ends on the trail; the few metres to the place
  itself are not counted.

## Routes

From the start, Dijkstra on the path length up to 25 km. Destinations: the
anchored summits, lakes, refuges and cols at least 250 m away, the nearest
of each name, 20 per kind at most. For each:

- **aller simple**: the shortest path;
- **aller-retour**: the same path back (if the total is ≤ 40 km): twice the
  distance, D+ = D−;
- **boucle**: the shortest way back with the way out made 6 times dearer;
  kept when at most 25 % of the way back is on the way out (a « raquette »
  is a loop) and the total is ≤ 40 km. Named « Boucle par <destination> ».

Metrics: distance and D+ / D− over the 25 m pieces, highest point, hardest
grade (stretches not graded never exclude a route; « + non coté » marks a
route that has some).

## Time

- **With a profile** (visitor's local one or the account's, US-25): the
  existing `physio::estimate` over the route's 25 m segments, at the middle
  of Z2, moving time only, with « Ravitaillement nécessaire » when the
  glycogen reaches the threshold. Row footnote: « selon votre profil · zone 2
  · temps de mouvement ».
- **Without a profile**: Tobler 1993, v = 6 · exp(−3,5 · |tan θ + 0,05|)
  km/h over the same segments (5,04 km/h on the flat). The list says
  « Estimation générique (Tobler) — créez votre profil pour un temps
  personnalisé » with « Créer mon profil » (the US-25 form).
- Consistency with the Réaliste (same engine): a run at constant Z2 without
  stops is within 1 % of the estimate at 1 h and 3 % at 2 h 10. Beyond, the
  US-26 zone control lowers the effort as the displayed HR drifts (+5 % per
  100 min after 15 min) while the US-25 estimate keeps the reference effort,
  so the run is slower: 5 % at about 2 h 50, 7 to 8 % at 4 h
  (`long_routes_drift_beyond_5_percent`).
- **Known limit:** the page's rule « le temps réalisé en Réaliste à effort
  Z2 constant, sans arrêt, doit s'écarter de moins de 5 % de l'estimé » is
  met only for routes up to about **2 h 50** of estimated time. Beyond, the
  Réaliste run is slower than the estimate by more than 5 % (about 7 to 8 %
  at 4 h). The estimate is kept as the US-25 `physio::estimate`, unchanged
  (PO decision: reuse the model); the gap is reported to the PO.

## Filters and sort

All strict, all ANDed, bounds inclusive:

| Filter | Control |
| --- | --- |
| Départ | refuges, car parks, « Position actuelle » |
| Durée estimée | two-thumb slider 0 – 8 h by 15 min (8 h: no maximum) |
| D+ max | 100 – 2 500 m by 50 m (2 500: no limit) |
| Technicité max | T1 … T6 pills in the US-19 colours; click again for all |
| Altitude max | 1 000 – 3 500 m by 50 m (3 500: no limit) |
| Type | Boucle, Aller-retour, Aller simple |
| Destination | Sommet, Lac, Refuge, Col |

US-29 adds « Point d'eau sur le parcours » (a comment marks its place in
`Filters` and in the markup).

One sort: temps estimé (default), distance, D+, altitude max (highest
first), technicité (easiest first). Ties: estimated time, then name, then id.

## Panel and map

- « Découvrir » pill under « En ligne » (under « Traces · Photos » when
  « En ligne » is hidden), and a « Découvrir » button on each refuge row of
  the search. No key. Escape closes it, like the other panels.
- Exclusive with « Traces · Photos » and « En ligne »: opening one closes
  the others.
- The routes passing the filters are drawn in the accent, draped, over the
  trails and even when « Sentiers » is hidden (L); the row under the pointer
  (or clicked) is drawn wider with a halo, with the start marker and the
  destination label (« Pico de Aneto · 3 404 m »). Closing the panel clears
  them.
- Row actions: « Voir » (the US-16 flight to the start) and « Partir en
  Réaliste » (the Trail, the runner at the start facing the route, Réaliste;
  without a profile the US-25 form opens and the Réaliste starts once it is
  saved).

## Hooks

- `pyren3dDecouvrirOpen(opts?)`: opens the panel; `opts` is a start (id,
  name or `"position"`) or `{ start }`.
- `pyren3dDecouvrirSet({ start, reset, filters: { durationMin, durationMax
  (minutes), ascentMax, altitudeMax (m), techMax: "T3", types: ["boucle",
  "aller-retour", "aller-simple"], destinations: ["sommet", "lac", "refuge",
  "col"] }, sort: "temps" | "distance" | "dplus" | "altitude" |
  "technicite", hover, select, voir, realiste, close })`; `null` clears a
  bound.
- `pyren3dDecouvrirInfo()`: JSON with `open`, `ready`, `start`,
  `timeSource` (`profile` / `tobler`), `filters`, `sort`, `total`, `count`,
  `results` (name, type, destination, distance, D+, D−, altitude max,
  technicity, time, source, refuel), `hover`, `selected`, `focus`,
  `highlighted` (routes, segments, focus segments, Sentiers layer state),
  `graph`, `buildMs`, `computeMs`.
- `pyren3dDecouvrirHover(i)`: the row in focus (`null` or −1: none).

## Performance

Built on demand in the page, no offline pre-computation. Native release on
the committed extracts: network 34 ms (2 172 nodes, 2 538 edges, 57 starts,
245 destinations), routes and Z2 times from the Renclusa 19 ms (209 routes).
Nothing runs per frame but the projection of the two markers.

## US-34: gear badge and filter

Each route gets a gear badge computed on its edges (sampled every 5 m,
cached per edge): « Crampons », « Crampons + piolet » (glacier or the
model's névé), « Crampons selon météo » (only the frozen state of the
chosen weather asks for it). Strict filter « Matériel technique : Tous /
Aucun / Crampons / Crampons et piolet » (`Filters::materiel`,
`select_with_gear`); « Matériel manquant dans le Sac » in amber when the
Sac lacks the gear. The estimated time is unchanged (required gear assumed,
no gesture). Hooks: `pyren3dDecouvrirSet({ filters: { materiel } })`,
`pyren3dDecouvrirInfo().results[].gearBadge`, `pyren3dMaterielInfo().discover`.
See [`materiel.md`](materiel.md).

## US-36: refuges

The filter « Point d'eau sur le parcours » also counts the guarded refuges
and gîtes within 30 m of the route that are open at the estimated passage
(scene time + the US-27 estimate spread along the route, seasons of
`refuges-saisons.v1.json`, 7 h – 21 h). A route with such a refuge gets the
badge « Ravitaillement possible : Refugio de la Renclusa ».
`pyren3dDecouvrirInfo().results[i]` adds `refugesOpen`, `refugesUnverified`,
`refugesClosed`, `refugeBadge`.
