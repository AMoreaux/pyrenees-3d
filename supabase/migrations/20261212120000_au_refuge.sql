-- US-36 « Ravitaillement aux refuges »: the « Au refuge » sub-section of
-- the Sac's Alimentation column (choice 36.1 C).
--
-- `public.sac.au_refuge`: a JSON array of at most 10 articles, each
-- `{nom, glucides_g_par_portion, kind, masse_g_par_portion, quantite,
-- mode, cible}` — values typed by the user (or copied from an article of
-- the Sac or a verified entry of the catalogue): nothing is invented.
-- `mode` is `sur_place` or `emporte`; `cible` is `premier` (« premier
-- refuge gardé ouvert ») or the OSM id of a guarded refuge or gîte.
-- Nullable: null or missing means nothing planned. The app validates every
-- value again when it reads the row. Food items are not health data: no
-- consent step, like the US-28 articles.
--
-- The existing owner-only RLS policies of `public.sac` (`sac_*_own`) cover
-- the new column: nothing to add, nothing is granted to `anon`. Nothing of
-- this is ever broadcast by the multiplayer (US-24).
--
-- The column name matches `COLUMN` (crates/pyren3d-terrain/src/
-- ravitaillement/au_refuge.rs); a unit test checks it. The app keeps
-- working before this migration is applied: the Sac is saved without these
-- articles (a discreet message says so) and the local copy keeps them.
--
-- Strictly additive and idempotent: `add column if not exists`, the
-- constraint dropped first.

alter table public.sac add column if not exists
  au_refuge jsonb;

alter table public.sac drop constraint if exists sac_au_refuge_check;
alter table public.sac add constraint sac_au_refuge_check check (
  au_refuge is null or (
    jsonb_typeof(au_refuge) = 'array'
    and jsonb_array_length(au_refuge) <= 10
    and pg_column_size(au_refuge) <= 8192
  )
);

comment on column public.sac.au_refuge is
  'US-36: JSON array (at most 10) of {nom, glucides_g_par_portion, kind, masse_g_par_portion, quantite, mode (sur_place|emporte), cible (premier|OSM id)}; null = nothing planned.';
