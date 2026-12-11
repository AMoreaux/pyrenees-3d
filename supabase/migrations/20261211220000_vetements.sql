-- US-31 « Vêtements et bilan thermique »: the clothing layers of the Sac.
--
-- `public.sac.vetements`: the Vêtements column of the Sac, a JSON array of
-- at most 12 objects `{nom, type, masse_g, impermeable, clo,
-- portee_au_depart}` typed by the user (`type` one of maillot_court,
-- maillot_long, short, collant, pantalon, polaire, veste, veste_isolante,
-- autre; `clo` null = the default of the type, an indicative designer
-- hypothesis of `modele-physio.v1.json`). Nullable: null or missing means
-- no layer. The app validates each item again when it reads the row.
-- Clothing is not health data: no consent step, like the food of US-28 and
-- the water of US-29.
--
-- The existing owner-only RLS policies of `public.sac` (`sac_*_own`) cover
-- the new column: nothing to add, nothing is granted to `anon`. Nothing of
-- this is ever broadcast by the multiplayer (US-24): the outfit colour stays
-- the only visual identity (PO decision 6.11).
--
-- The column name matches `SacRow` (crates/pyren3d-terrain/src/physio/sac.rs,
-- `CLOTHING_COLUMN`); a unit test checks it. The app keeps working before
-- this migration is applied: the Sac is saved without the layers (a discreet
-- message says so) and the local copy keeps them.
--
-- Idempotent: `add column if not exists`, the constraint dropped first.

alter table public.sac add column if not exists
  vetements jsonb;

alter table public.sac drop constraint if exists sac_vetements_check;
alter table public.sac add constraint sac_vetements_check check (
  vetements is null or (
    jsonb_typeof(vetements) = 'array'
    and jsonb_array_length(vetements) <= 12
    and pg_column_size(vetements) <= 8192
  )
);

comment on column public.sac.vetements is
  'US-31: JSON array (<= 12) of {nom, type, masse_g (1-3000), impermeable, clo (0-3 or null = default of the type), portee_au_depart}; null = no layer.';
