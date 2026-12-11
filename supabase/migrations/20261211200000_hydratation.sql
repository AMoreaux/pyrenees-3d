-- US-29 « Hydratation »: the water the runner carries (containers of the
-- Sac) and the personal sweat rate of the runner's profile.
--
-- 1. `public.sac.contenants`: the Eau column of the Sac, a JSON array of at
--    most 10 objects `{nom, contenance_l, quantite, masse_vide_g,
--    plein_au_depart}` typed by the user (no catalogue, no invented mass);
--    the app validates each item again when it reads the row. Not health
--    data: no consent step, like the food of US-28.
-- 2. `public.profil_physio.sweat_*`: the sweat rate (L/h) and its
--    measurement conditions (apparent temperature, °C; HR zone 1–5 of the
--    effort). Nullable: empty means 1,0 L/h « à mesurer » (PO 6.10). They
--    are health data and follow the profile's consent rule: a row of
--    `profil_physio` exists only with consent (`consent_at`), and revoking
--    the consent deletes the whole row, these columns with it.
--
-- The existing owner-only RLS policies of both tables (`sac_*_own`,
-- `profil_physio_*_own`) cover the new columns: nothing to add, nothing is
-- granted to `anon`. Nothing of this is ever broadcast by the multiplayer
-- (US-24).
--
-- Column names match `SacRow` (crates/pyren3d-terrain/src/physio/sac.rs)
-- and `ProfilPhysioRow` (physio/profile.rs); unit tests check them. The app
-- keeps working before this migration is applied: the Sac and the profile
-- are saved without the new columns (a discreet message says so) and the
-- local copy keeps everything.
--
-- Idempotent: `add column if not exists`, every constraint dropped first.

alter table public.sac add column if not exists
  contenants jsonb not null default '[]'::jsonb;

alter table public.sac drop constraint if exists sac_contenants_check;
alter table public.sac add constraint sac_contenants_check check (
  jsonb_typeof(contenants) = 'array'
  and jsonb_array_length(contenants) <= 10
  and pg_column_size(contenants) <= 8192
);

comment on column public.sac.contenants is
  'US-29: JSON array (<= 10) of {nom, contenance_l (0.1-3.0), quantite (1-6), masse_vide_g (0-1000 or null), plein_au_depart}.';

alter table public.profil_physio add column if not exists
  sweat_rate_l_h double precision;
alter table public.profil_physio add column if not exists
  sweat_ref_temp_c double precision;
alter table public.profil_physio add column if not exists
  sweat_ref_zone smallint;

alter table public.profil_physio drop constraint if exists profil_physio_sweat_rate_check;
alter table public.profil_physio add constraint profil_physio_sweat_rate_check check (
  sweat_rate_l_h is null or sweat_rate_l_h between 0.3 and 3.0
);
alter table public.profil_physio drop constraint if exists profil_physio_sweat_temp_check;
alter table public.profil_physio add constraint profil_physio_sweat_temp_check check (
  sweat_ref_temp_c is null or sweat_ref_temp_c between -10 and 40
);
alter table public.profil_physio drop constraint if exists profil_physio_sweat_zone_check;
alter table public.profil_physio add constraint profil_physio_sweat_zone_check check (
  sweat_ref_zone is null or sweat_ref_zone between 1 and 5
);

comment on column public.profil_physio.sweat_rate_l_h is
  'US-29: personal sweat rate, L/h (null: 1.0 L/h to be measured, PO 6.10). Health data, stored only with consent.';
comment on column public.profil_physio.sweat_ref_temp_c is
  'US-29: apparent temperature of the sweat-rate measurement, °C.';
comment on column public.profil_physio.sweat_ref_zone is
  'US-29: heart-rate zone (1-5) of the effort of the sweat-rate measurement.';
