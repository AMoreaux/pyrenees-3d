# Catalogue d'équipements et de ravitaillement (US-38)

Real products (gels, flasks, jackets, crampons…) to fill the Sac in one
click, with a search and filters, next to the manual « Personnalisé » entry
of US-28 / 29 / 31 / 34. No physiological constant is added: the catalogue
only fills the fields the Sac already reads.

Code: `crates/pyren3d-terrain/src/catalogue/` (pure, tested: types,
validation, search, copies, markup), `crates/pyren3d-viewer/src/sac/catalogue.rs`
(fetch, drawer state, events, `localStorage`), `crates/pyren3d-viewer/catalogue.css`.
Data: `crates/pyren3d-viewer/donnees/` (copied as `donnees/` into the site by
Trunk, `copy-dir` in `index.html`).

## Files

| File | Role |
| --- | --- |
| `donnees/catalogue-equipements.v1.json` | The catalogue (26 entries today, all `verifie`, revision `2026-12-12`). |
| `donnees/catalogue-equipements.v1.schema.json` | JSON Schema 2020-12 (the `$schema` key lets an editor complete and validate). |
| `donnees/catalogue-equipements.ids.txt` | Registry of every id ever published: an id never disappears. |
| `tools/catalogue-verifier.mjs` | `npm run catalogue:verifier` (Node, no dependency, no network). |
| `crates/pyren3d-viewer/catalogue.test.mjs` | `node --test` of the verifier against the shipped file and broken copies. |

The file is **never compiled into the wasm**: the viewer fetches
`donnees/catalogue-equipements.v1.json` at the first opening of the Sac (or
of the drawer), keeps it in memory, and the browser caches it (ETag). It is
never stored in Supabase. The Rust tests read it with `include_str!` under
`#[cfg(test)]` only, and `cargo test` runs the same checks as the verifier
(`catalogue::validate`): CI refuses an invalid shipped file twice.

## Schema (v1)

Root: `version_schema` (constant 1), `revision` (AAAA-MM-JJ, copied into the
Sac), `avertissement` (shown at the foot of the drawer), `articles`, free
`x_…` fields (ignored).

Common fields of an article: `id` (lower-case ASCII and dashes,
`marque-produit-variante`, stable forever), `categorie` (`alimentation`,
`hydratation`, `vetement`, `alpinisme`), `marque`, `produit`, `variante`
(optional), `masse_g` (one unit: packed portion, empty container, garment at
the given size, pair of crampons or poles), `alias` (search words),
`verification` (`statut` `a_verifier` | `verifie`, `le` required when
verified), `source` (`type`, `url`, `consulte_le`; required with URL and date
for a verified entry), `notes`, `retire` (hides the entry from the picker,
never deleted), free `x_…` fields.

| Block | Fields | Read by |
| --- | --- | --- |
| `alimentation` | `forme`, `glucides_g` per portion, `type_glucides` (`glucose_seul`, `glucose_fructose`, `non_precise`), `ratio_glucose_fructose`, `dilution_ml`, `sodium_mg`, `cafeine_mg` | US-28 article: carbohydrates, mass; `glucose_fructose` → glucose + fructose, `glucose_seul` and `non_precise` → glucose only (60 g/h cap, D38-11). Ratio, sodium, caffeine and dilution are shown only. |
| `hydratation` | `type` (`flasque`, `poche`, `bouteille`, `flasque_filtrante`, `filtre`), `volume_ml`, `filtration` | US-29 container: capacity `volume_ml / 1000`, empty mass `masse_g`, `filtre` for a filtering flask or a filter. |
| `vetement` | `couche`, `zone`, `type_iso9920`, `clo` (`null` = clo of the type) with `clo_origine` when numeric, `impermeable`, `coupe_vent` | US-31 layer: ISO 9920 type, mass, waterproof; windproof stored and shown; clo of the type (D38-10). |
| `alpinisme` | `type` (`crampons`, `piolet`, `batons`), `usages` ⊂ `neve` / `glacier` / `pente_raide`, `materiau`, `longueur_cm`, `fixation` | US-34 row of its type: carried, mass, name, usages. |

Evolution: an optional field or a new enum value stays v1 (the app skips an
entry it cannot read and counts it, it never fails the whole file); a
renaming, a removal or a change of unit creates the v2, with a migration of
the Sac's copies.

## Adding an article (procedure for Antoine)

1. Open `crates/pyren3d-viewer/donnees/catalogue-equipements.v1.json` (the
   `$schema` key lets the editor complete and validate).
2. Copy an entry of the same category at the end of `articles`, give it a
   new `id` `marque-produit-variante`, and add that id at the end of
   `catalogue-equipements.ids.txt`. Never rename nor reuse an id.
3. Copy mass and characteristics from the manufacturer's sheet or the
   packaging. A missing value: leave the optional field out, or
   `non_precise` for the type of carbohydrates; invent nothing.
4. Fill `source` (type, URL, date); after review, set `verification` to
   `verifie` with the date.
5. To withdraw a product, `"retire": true` rather than a deletion. Increment
   `revision` (today's date).
6. Run `npm run catalogue:verifier` (schema, unique ids, no id disappeared,
   source and date for each verified entry, clo with its origin), then
   `cargo test -p pyren3d-terrain catalogue`. CI refuses an invalid file.

## The drawer (state « Prête » only)

Each « + Ajouter » of the Sac (Alimentation, Eau, Vêtements, and the new one
in « Matériel technique ») opens the Catalogue drawer in the right half of
the Sac, prefiltered on its category, the focus in the search; the left half
becomes the compact « Dans le Sac » list. During a run every « + Ajouter » is
hidden and the drawer closes (D38-13).

* Header « Catalogue · rév. 2026-12-12 · 26 articles · marques sans logo »,
  search field with the exact result count and ×.
* Search: case and accents ignored (US-08 folding), apostrophes and dots too
  (« naak » → Näak, « arcteryx » → Arc'teryx, « overstims » → Overstim.s);
  fields brand, product, variant, aliases, form / type; words in AND, each
  matching the start of a word (« sal 500 » → Salomon Soft Flask 500 ml).
  Order: relevance (exact word before word start; brand and product before
  aliases, before variant and form), then alphabetical, « Générique » last.
  Never by popularity: nothing is counted.
* Chips: one category (Tout, Alimentation, Hydratation, Vêtements, Alpinisme,
  Récents); brands of that category, several at once (OR between them, AND
  with the rest), alphabetical, one neutral style, 7 visible then « + n ▾ ».
* Rows: product · variant, key values (mass, carbohydrates and type, volume
  and « filtre », layer, usages), « + » that becomes « − n + »; at 0 the line
  leaves the Sac with « Annuler » for 5 s. Caps 99 portions of food, 9 of
  anything else (designer hypothesis); a US-34 row holds one item, so its
  counter stops at 1.
* Tooltip (`title`): every value, the notes, the source and its URL **as
  text**, the dates. No link, logo, image, brand colour, price, rating or
  « recommandé » (D38-9, decision 6.9); the catalogue's mention at the foot.
* Keyboard inside the search only: ↑ / ↓ choose, Entrée adds one unit,
  Échap closes the drawer then the Sac. Global shortcuts are already ignored
  in text fields; no new binding.
* « + Personnalisé (saisie manuelle) » under the list and in the empty or
  offline states opens the manual form of the category: the US-28 form for
  the food (unchanged fields), the container form (now with « Filtre »), the
  layer form (now with « Coupe-vent »), the US-34 rows for the gear (type,
  « Emporté », mass).
* Offline without cache: « Catalogue indisponible hors ligne »;
  « Personnalisé » keeps working.
* « Récents »: the 12 last entries added, most recent first, in
  `localStorage` `pyren3d.catalogue.recents.v1`, never synchronised.

The Sac's mass and the planned intake are recomputed at every click (copies
× quantities, plus the water and the gear).

## Copies in the Sac (D38-2)

Every line of the Sac is a copy: `origine` (`catalogue`; absent means
`personnalise`), `reference { id, revision, statut }`, `modifie`, the values
and the quantity, flattened into the existing lines (`Article`, `Contenant`,
`Couche`, the US-34 rows) with `#[serde(default)]`: a Sac saved before US-38
loads unchanged and writes the same JSON. The engine reads the copy only.

* Pills: cyan « Personnalisé » for a typed line, « modifié » for a copy whose
  values the user changed in its form (the quantity does not count; a
  modified copy is no longer driven by the drawer's counter).
* Update: in the state « Prête » only, a line whose entry changed in a newer
  revision carries « Valeurs mises à jour dans le catalogue · Appliquer ·
  Garder ». Appliquer copies the new values (quantity, « plein » and
  « portée » kept); Garder keeps the values and acknowledges the revision.
  Nothing automatic, never during a run, never in a bilan or a ghost.
* A retired entry stays in the Sac with « retiré du catalogue ».

Storage is the existing one: `localStorage` `pyren3d.sac.v1` /
`pyren3d.materiel.v1` for a visitor, the `public.sac` row for an account.
Migration `supabase/migrations/20261212150000_catalogue.sql` widens only the
size bound of the `materiel` column (1 KiB → 4 KiB: three copies with name,
usages and reference can exceed 1 KiB in `jsonb`), same keys, same RLS, no
data change; the other columns' checks bound only type, count and size.
Quantities: food 1–99 (was 50), containers 1–9 (was 6), to match the caps.

## Links with the other stories

* **US-29 / US-32 — filters, decision 38.1 A.** With a filter in the Sac
  (`filtre` on a container), a source without a potability tag offers
  « Remplir et filtrer » by hand (20 s per container, the US-32 game
  hypothesis); the water is « filtrée », the source keeps « potabilité non
  garantie » (pill, Eau column note). Autoplay and ghost fill such a source
  automatically « filtrée » without a pause (event `Refill { filtered }`,
  « Remplissage filtré »), deterministically; without a filter the US-32
  alert is unchanged.
* **US-34 — usages.** An item counts as good gear on its usages only:
  crampons without `pente_raide` do not lift the refusal on a steep slope
  (θ above the piolet threshold of its class row), without `glacier` on a
  glacier, without `neve` on snow, névé or frozen ground. Typed rows and old
  Sacs count for every usage (US-34 unchanged). With the crampons on but not
  made for the terrain no gesture helps: the autoplay pauses on the alert,
  the ghost stops (« Partiel »). Bâtons: mass only (PO 34.1 A).
* **US-36 — Au refuge (36.1 C).** The « Catalogue » group of « + Ajouter au
  refuge… » lists the loaded catalogue's Alimentation entries offered
  (verified, not retired); a choice copies its values into the form. The
  former empty hook `catalogue-aliments.v1.json` is removed.
* **US-32 — bilan and ghost.** The Sac's names (product names of the
  copies) appear in the intake events, the bilan and the ghost summary
  (« Apports : Maurten Gel 100 × 3 »); the GPX contains no product name; a
  ghost generated before and after a new revision, Sac unchanged, gives the
  same `<trkseg>` byte for byte (tests). Nothing of the Sac or of the
  products is broadcast (US-24).

## Decision 38.2 A (entries « à vérifier »)

Production offers only `verifie` entries (none retired). A preview build —
the URL carries `?catalogue=apercu`, or the site is served from `localhost`
/ `127.0.0.1` — also offers the `a_verifier` ones, with the amber « à
vérifier » pill. All 26 shipped entries are verified today.

## Performance

Designer target: filtering 1 000 entries in under 5 ms per keystroke (Iris
Xe 1080p). The index folds every entry once per load; a keystroke only
compares word prefixes. Measured by `catalogue::tests::filtering_1000_entries_per_keystroke_is_fast`
(1 000 synthetic entries, 8 brands, 20 queries × 10 rounds), on the
development container (x86-64, 12 December 2026):

| Build | Per keystroke |
| --- | --- |
| `cargo test --release` | 0,045 ms |
| `cargo test` (debug) | 0,33 ms |

The test asserts a generous 100 ms bound so that it never flakes on a slow
CI runner. Nothing is computed during a run.

## Hooks (development)

`pyren3dSacInfo().catalogue`: `state` (`idle`, `loading`, `ready`,
`failed`), `loaded`, `revision`, `count`, `offered`, `preview`,
`drawerOpen`, `ready` (state « Prête »), `chip`, `query`, `brands`,
`brandsOn`, `results` (ids in order), `selected`, `recents`, `undo`,
`error`, `filterInSac`, `lines` (each line of the Sac and its state:
`Personnalise`, `Copie`, `Modifie`, `MiseAJour`, `Retire`).
`pyren3dSacInfo().catalogueEntries` counts the Alimentation entries offered
to « Au refuge ».
