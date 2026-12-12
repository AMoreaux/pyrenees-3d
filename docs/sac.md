# Sac et alimentation (US-28)

Carry carbohydrates, eat them during a Réaliste run, and see the effect on
the glycogen. This story opens the Sac panel (key **O**), filled by US-29
(water) and US-31 (clothing).

Code: `crates/pyren3d-terrain/src/physio/sac.rs` (articles, Sac, gut pool,
reminder, account row) and `sac_ui.rs` (panel, forecast banner, Réaliste
texts), pure and tested natively; in the viewer, `sac.rs` (page, storage,
hooks), `app_sac.rs` (frame loop), `sac.js` (transport), `sac.css`.

## Articles

Typed by the user from the packaging (« Personnalisé »), or copied from the
US-38 catalogue of real products (see [`catalogue.md`](catalogue.md)): name
(1–40 characters), carbohydrates per portion (0–200 g), type (glucose seul,
or glucose + fructose), mass per portion (1–2 000 g), quantity (1–99; was
1–50 before US-38, to match the drawer's cap of 99), at most 30 articles.
No preset value anywhere: the Sac is empty by default. Loading a stored Sac
drops invalid articles.

US-38: every « + Ajouter » of the Sac (Alimentation, Eau, Vêtements,
Matériel technique) opens the Catalogue drawer in the right half of the
panel, in the state « Prête » only (hidden during a run); « + Personnalisé
(saisie manuelle) » opens the forms described here. Each line is a copy
(`origine`, `reference { id, revision, statut }`, `modifie`, optional keys
of the existing JSON: old Sacs load unchanged); typed lines carry the cyan
« Personnalisé » pill, edited copies « modifié », retired entries
« retiré du catalogue », and in « Prête » a changed entry proposes
« Valeurs mises à jour dans le catalogue · Appliquer · Garder ».

## Model (`modele-physio.v1.json`, group `alimentation`)

| Parameter | Value | Status |
|---|---|---|
| `repere_g_h` | 30–60 g/h, ~90 g/h with multiple transportable carbohydrates beyond ~2,5 h | Published: Jeukendrup 2014 (Sports Med); Thomas, Erdman and Burke 2016 (ACSM, Med Sci Sports Exerc) |
| `plafond_glucose_g_h` | 60 g/h | Hypothesis: the landmark used as an availability cap |
| `plafond_multi_g_h`, `seuil_multi_h` | 90 g/h, 2,5 h | Hypothesis: only for glucose + fructose portions, once the session lasted 2,5 h |
| `delai_absorption_s` | 900 s | Hypothesis |
| `rappel_s` | 2 700 s | Hypothesis |

- Eating a portion puts its grams in a gut pool; each portion is available
  15 min later; available grams leave the pool at most at the caps (60 g/h
  in total for glucose and for every portion before 2,5 h; 90 g/h in total
  after, the extra 30 g/h only from glucose + fructose). `eaten = absorbed +
  pending`.
- The absorbed rate is `Modifiers::carb_intake_g_per_h`; the US-25 step
  spares it 1 for 1 and at most up to the carbohydrate use of the moment
  (`(used − spared).max(0)`): the glycogen never rises, never exceeds G₀,
  standing still included. Without food the step is the US-25 one, bit for
  bit (tested).
- Documented limit: a single reservoir, 1 for 1; in reality exogenous
  carbohydrates mostly spare liver glycogen. A deficit empties the stock
  faster: the only « bonk » mechanism.
- Session time excludes pauses; « Manger » is disabled in pause.

## Panel

- Banner: the forecast hours still to come of the cell (`Meteo::forecast`,
  up to 12), Madrid local time, at the weather's reference point (runner in
  the Trail, walker on foot, ground at the centre of the view otherwise),
  rounded to 100 m, each temperature brought there by 6,5 °C/km: « Prévision
  16 h – 3 h · 2 400 m : −1 à 4 °C · vent jusqu’à 25 km/h O · ressenti −6 °C
  · averses de neige vers 18 h », then « Données météo : Open-Meteo.com (CC
  BY 4.0) ». Scenario or fallback: the current values with « Scénario Pluie
  : pas de prévision » (archive values: credit shown). Nothing yet: a
  loading line without credit.
- Alimentation: articles (« Gel · × 4 » / « Glucides saisis : 25 g · glucose
  + fructose · 32 g »), Modifier, ×, « + Ajouter un article » inline form.
  In the Réaliste: the run's stock (« reste 3 / 4 ») with « Manger » and the
  pool line; the run's stock is a snapshot of the Sac, refreshed by Sac
  changes until the first portion is eaten.
- Footer: Masse du sac (food only for now), Apport prévu « ≈ 45 g/h sur 4 h »
  against the landmark (a gentle note above it); the duration is the US-27
  estimate after « Partir en Réaliste » on a route, else « Durée prévue (h) »;
  reminder switch; « Partir en Réaliste » (the route in focus in Découvrir,
  else the Réaliste sub-mode of the Trail, else the Trail at the centre of
  the view; the profile form first without a profile).
- The panel does not pause the run and does not take the keyboard (only
  Escape: the form, then the panel). It closes when the profile form opens.

## Réaliste HUD and bilan

- Énergie: hatched zone right after the level, pending grams as a share of
  G₀, capped at 100 %; « + 25 g en absorption » next to the percentage.
- Top pill: « 45 min sans glucides · Sac : O » every 45 min without
  carbohydrates (not when switched off); « Réserves basses (23 %) · Sac : O »
  while the glycogen is at or below 25 % of G₀. Hidden with U.
- Bilan: « Glucides pris : 75 g » when food was packed or eaten.

## Découvrir badge

With a profile and packed carbohydrates, each route's « Ravitaillement
nécessaire » is recomputed with a constant intake `min(60 g/h, carbs /
estimated time)` from 15 min on; the times are those of the plain estimate
(never changed). An empty Sac leaves every route identical.

## Storage

- Visitor: `localStorage` `pyren3d.sac.v1`, never sent.
- Account: `public.sac`, one row per user (`user_id` primary key, default
  `auth.uid()`, cascade; `articles jsonb` array ≤ 30 items ≤ 16 KB;
  `rappel_actif`; `duree_prevue_h` 0,25–48 h; `updated_at` by trigger), RLS
  owner-only for `authenticated`, nothing for `anon`. At sign-in a row wins
  (copied locally); without a row, a non-empty local Sac is uploaded. A
  missing table or a failed request leaves the local copy in use with a
  discreet message; no retry loop (the next change tries once).
- Food is not health data: no consent step. Nothing is broadcast (US-24).

## Extension points

- US-29 (done, [`hydratation.md`](hydratation.md)): containers in the Eau
  column (`Sac::contenants`); water and empty containers in
  `Sac::mass_g`; « Boire » / « Remplir » buttons in the Sac (no new key);
  the `water_l` row of the bilan. The live carried mass (food left +
  water left + empty containers) now feeds `Modifiers::carried_kg` in the
  Réaliste (`Realiste::mods_now`); an empty Sac gives 0.
- US-31 (done, [`vetements.md`](vetements.md)): layers in the Vêtements
  column (`Sac::vetements`, `thermique::Couche`); every layer, worn or
  packed, in `Sac::mass_g` and in the live carried mass; `g_V` of the sweat;
  the isolation bar; « Mettre / Retirer » in the Réaliste (30 s). Column
  `public.sac.vetements` (`20261211220000_vetements.sql`, nullable); a table
  without it keeps the layers on this device (`CLOTHING_COLUMN`, one
  discreet message, no retry loop).
- US-32 (done, [`sortie.md`](sortie.md)): in the autoplay, « Automatique »
  eats along the Sac's plan (carbs / planned duration, g/h; articles in the
  Sac's order, a portion once due in full); without a plan nothing is eaten
  and the 45 min reminder becomes a pause on alert; « Sac vide » too. The
  bilan lists carbs eaten, mean rate and portions per article. The Sac gets
  « Générer un fantôme (GPX) » left of « Partir en Réaliste »
  ([`fantome.md`](fantome.md)); the ghost reads a snapshot of the Sac and
  consumes nothing.

## US-34: « Matériel technique »

Under the Vêtements column: crampons (paire), piolet, bâtons (paire), each
« Emporté » and a typed mass marked « hypothèse » (0,90 / 0,50 / 0,40 kg
proposed); in a run, « au sac / aux pieds / en main » and the gesture
buttons (« Chausser · 2 min », « Déchausser · 1 min », « Sortir · 15 s »,
« Ranger · 15 s »). The mass line reads « Masse du sac 3,9 kg dont matériel
1,8 kg »; every carried item counts in `carried_kg`. With a followed route:
« Itinéraire suivi », its badge and the thresholds of its classes. Stored
under its own local key (`pyren3d.materiel.v1`) and in the nullable
`public.sac.materiel` column (the `Sac` / `SacRow` structures are
unchanged: the column is added to the row JSON when the table has it).
See [`materiel.md`](materiel.md).

## US-35: hourly weather band

Under the banner's line, an unfoldable band (« replier ▴ / déplier ▾ »,
unfolded by default) from the chosen start to the estimated arrival + 2 h:
one column per hour at the point where the runner should be then (the
US-27 estimate of the run's route, of « Partir en Réaliste » or of the route
in focus in Découvrir, spread along the route in proportion to the
distance; without a route, 6 h + 2 h at the reference point): sky icon,
altitude, T and ressenti, mean wind · gust, precipitation bar (rain or snow
by the phase there), water point, crampons pictogram when the US-34 frozen
state is forecast. Chips « Du jour » and the nine scenarios with their
source day (they set the Habillage choice); start cursor now → +24 h by
quarter hours (the band and the Sac's ghost; a run still starts at the
scene time, US-32 D32-9); « au-delà de la prévision » marker; « Vigilance :
pluie de 7 h à 9 h · gel prévu au-dessus de 2 900 m dès 9 h 30 · crampons
prévus 9 h 40 – 12 h 20 » and the line « Gel prévu au-dessus de … dès … »
(US-34's left-over); « Données météo : Open-Meteo.com (CC BY 4.0) ». During
a run the band shows the run's frozen series from its start. Refuges on the
way: US-36 (`BandPlan::stops` takes them). Hooks: `pyren3dSacSet({ bandOpen,
depart, meteo })`, `pyren3dSacInfo().meteoBand`.

## US-36: « Au refuge » and the refuges in the Eau column

The Alimentation column gets a sub-section « Au refuge » (choice 36.1 C):
articles to take in a guarded refuge — name, carbohydrates per portion,
type, mass, quantity, mode « consommé sur place » / « emporté », target (a
guarded refuge or gîte, or « premier refuge gardé ouvert »). « + Ajouter au
refuge… »: « Personnalisé » (blank, nothing invented), a copy of one of the
Sac's articles (values typed by the user), or the US-38 catalogue (its
Alimentation entries offered, values copied; the group is hidden while the
catalogue is not loaded).
Stored under `pyren3d.sac.au_refuge.v1` and the nullable column
`public.sac.au_refuge` (migration `20261212120000_au_refuge.sql`; without it
the articles stay on this device, discreet message). Nothing is carried at
the start: an « emporté » article joins the run's stock (and `carried_kg`)
when taken.

The Eau column counts the refuges of the route apart (« Points d'eau sur
l'itinéraire : 3 · 2 sources, 1 refuge », « dont … · 1 refuge à ouverture non
vérifiée », « Refuge de Vénasque : fermé à 16 h 10 ») and shows « Départ :
refuge gardé · eau disponible » at « Prête » within 30 m of an open guarded
refuge (or when the route starts at one). See [`refuges.md`](refuges.md).
