-- US-34 « Matériel d'alpinisme »: the « Matériel technique » section of
-- the Sac (crampons, piolet, bâtons).
--
-- `public.sac.materiel`: a JSON object with exactly the three fixed rows
-- `crampons`, `piolet`, `batons`, each `{emporte, masse_kg}` (« Emporté »
-- and the mass typed by the user, 0,01 to 3 kg; the proposed 0,9 / 0,5 /
-- 0,4 kg are designer hypotheses of `modele-physio.v1.json`). Nullable:
-- null or missing means nothing carried. The app validates every value
-- again when it reads the row. Gear is not health data: no consent step,
-- like the food of US-28, the water of US-29 and the layers of US-31.
--
-- The existing owner-only RLS policies of `public.sac` (`sac_*_own`) cover
-- the new column: nothing to add, nothing is granted to `anon`. Nothing of
-- this is ever broadcast by the multiplayer (US-24, decision 6.11).
--
-- The column name matches `COLUMN` (crates/pyren3d-terrain/src/physio/
-- materiel.rs); a unit test checks it. The app keeps working before this
-- migration is applied: the Sac is saved without the gear (a discreet
-- message says so) and the local copy keeps it.
--
-- Strictly additive and idempotent: `add column if not exists`, the
-- constraint dropped first.

alter table public.sac add column if not exists
  materiel jsonb;

alter table public.sac drop constraint if exists sac_materiel_check;
alter table public.sac add constraint sac_materiel_check check (
  materiel is null or (
    jsonb_typeof(materiel) = 'object'
    and pg_column_size(materiel) <= 1024
    and (materiel - 'crampons' - 'piolet' - 'batons') = '{}'::jsonb
  )
);

comment on column public.sac.materiel is
  'US-34: JSON object {crampons, piolet, batons}, each {emporte (boolean), masse_kg (0.01-3)}; null = nothing carried.';
