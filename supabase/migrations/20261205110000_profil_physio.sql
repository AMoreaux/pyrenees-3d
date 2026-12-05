-- US-25 « Profil coureur et modèle physiologique »: the runner's profile.
--
-- One row per account. FC (heart rate) and VO2max can be health data (GDPR
-- art. 9): a row exists ONLY with the user's explicit consent, given in the
-- profile form (« J'accepte d'enregistrer ces données de santé dans mon
-- compte »), and `consent_at` records when. Without consent the profile
-- stays in the browser's localStorage and nothing is sent. Revoking the
-- consent deletes the row (the app keeps a local copy on that device).
-- Visitors (`anon`) have no access at all. Nothing of this table is ever
-- broadcast by the multiplayer (US-24).
--
-- Column names match `ProfilPhysioRow` in
-- crates/pyren3d-terrain/src/physio/profile.rs (a unit test checks them).
-- Ranges match the form's validation. `source` prepares the Coros import
-- (US-12b); `params_version` is the version of `modele-physio.v1.json`.
--
-- Idempotent: `create table if not exists`, every policy dropped first.

create table if not exists public.profil_physio (
  user_id uuid primary key default auth.uid() references auth.users (id) on delete cascade,
  mass_kg double precision not null check (mass_kg between 30 and 200),
  vo2max double precision not null check (vo2max between 20 and 90),
  hr_max double precision not null check (hr_max between 120 and 230),
  hr_rest double precision not null check (hr_rest between 30 and 110),
  age double precision check (age is null or age between 10 and 100),
  threshold_hr double precision check (threshold_hr is null or threshold_hr between 60 and 230),
  threshold_pace_s_per_km double precision check (
    threshold_pace_s_per_km is null or threshold_pace_s_per_km between 150 and 900
  ),
  carb_availability text not null default 'normal' check (carb_availability in ('low', 'normal', 'high')),
  carb_stock_g double precision check (carb_stock_g is null or carb_stock_g between 100 and 1000),
  vo2max_estimated boolean not null default false,
  hr_max_estimated boolean not null default false,
  source text not null default 'manuel' check (source in ('manuel', 'coros')),
  consent_at timestamptz not null,
  params_version integer not null default 1 check (params_version >= 1),
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  check (hr_max - hr_rest >= 30)
);

comment on table public.profil_physio is
  'Runner profile (US-25), one row per user, stored only with explicit health-data consent (consent_at). Owner-only via RLS.';
comment on column public.profil_physio.consent_at is
  'When the user consented to store these health data in their account. Revoking deletes the row.';
comment on column public.profil_physio.vo2max is
  'VO2max measured on the plain (0 m), ml/kg/min. *_estimated: value from the « Estimer » button (Uth 2004, Tanaka 2001).';

-- Keep updated_at current on every update.
create or replace function public.profil_physio_touch_updated_at()
returns trigger
language plpgsql
set search_path = ''
as $$
begin
  new.updated_at := now();
  return new;
end;
$$;

drop trigger if exists profil_physio_touch_updated_at on public.profil_physio;
create trigger profil_physio_touch_updated_at
  before update on public.profil_physio
  for each row execute function public.profil_physio_touch_updated_at();

-- Row level security: a user only sees and changes their own profile.
-- Nothing is granted to `anon`.
alter table public.profil_physio enable row level security;

drop policy if exists "profil_physio_select_own" on public.profil_physio;
create policy "profil_physio_select_own" on public.profil_physio
  for select to authenticated
  using ((select auth.uid()) = user_id);

drop policy if exists "profil_physio_insert_own" on public.profil_physio;
create policy "profil_physio_insert_own" on public.profil_physio
  for insert to authenticated
  with check ((select auth.uid()) = user_id);

drop policy if exists "profil_physio_update_own" on public.profil_physio;
create policy "profil_physio_update_own" on public.profil_physio
  for update to authenticated
  using ((select auth.uid()) = user_id)
  with check ((select auth.uid()) = user_id);

drop policy if exists "profil_physio_delete_own" on public.profil_physio;
create policy "profil_physio_delete_own" on public.profil_physio
  for delete to authenticated
  using ((select auth.uid()) = user_id);
