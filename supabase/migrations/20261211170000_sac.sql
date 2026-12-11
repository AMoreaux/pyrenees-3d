-- US-28 « Sac et alimentation »: the runner's Sac (packed food).
--
-- One row per account. The articles are typed by the user from the
-- packaging (name, carbohydrates per portion, glucose or glucose + fructose,
-- mass per portion, quantity): no catalogue, no invented value. Food items
-- are not health data: no consent step (unlike `profil_physio`). Visitors
-- keep their Sac in the browser's localStorage and nothing is sent; a
-- signed-in account also keeps a local copy, and the app keeps working when
-- this table is missing or a request fails. Visitors (`anon`) have no
-- access at all. Nothing of this table is ever broadcast by the multiplayer
-- (US-24).
--
-- Column names match `SacRow` in crates/pyren3d-terrain/src/physio/sac.rs
-- (a unit test checks them). `articles` is a JSON array of at most 30
-- objects `{nom, glucides_g_par_portion, kind, masse_g_par_portion,
-- quantite}`; the app validates each item again when it reads the row.
-- US-29 (water) and US-31 (clothing) will add their own columns here.
--
-- Idempotent: `create table if not exists`, every policy dropped first.

create table if not exists public.sac (
  user_id uuid primary key default auth.uid() references auth.users (id) on delete cascade,
  articles jsonb not null default '[]'::jsonb check (
    jsonb_typeof(articles) = 'array'
    and jsonb_array_length(articles) <= 30
    and pg_column_size(articles) <= 16384
  ),
  rappel_actif boolean not null default true,
  duree_prevue_h double precision check (duree_prevue_h is null or duree_prevue_h between 0.25 and 48),
  updated_at timestamptz not null default now()
);

comment on table public.sac is
  'Runner Sac (US-28): packed food typed by the user, one row per user. Not health data. Owner-only via RLS.';
comment on column public.sac.articles is
  'JSON array (<= 30) of {nom, glucides_g_par_portion, kind: glucose | glucose_fructose, masse_g_par_portion, quantite}.';
comment on column public.sac.rappel_actif is
  'Discreet reminder after 45 min without carbohydrates in the Réaliste.';

-- Keep updated_at current on every update.
create or replace function public.sac_touch_updated_at()
returns trigger
language plpgsql
set search_path = ''
as $$
begin
  new.updated_at := now();
  return new;
end;
$$;

drop trigger if exists sac_touch_updated_at on public.sac;
create trigger sac_touch_updated_at
  before update on public.sac
  for each row execute function public.sac_touch_updated_at();

-- Row level security: a user only sees and changes their own Sac.
-- Nothing is granted to `anon`.
alter table public.sac enable row level security;

drop policy if exists "sac_select_own" on public.sac;
create policy "sac_select_own" on public.sac
  for select to authenticated
  using ((select auth.uid()) = user_id);

drop policy if exists "sac_insert_own" on public.sac;
create policy "sac_insert_own" on public.sac
  for insert to authenticated
  with check ((select auth.uid()) = user_id);

drop policy if exists "sac_update_own" on public.sac;
create policy "sac_update_own" on public.sac
  for update to authenticated
  using ((select auth.uid()) = user_id)
  with check ((select auth.uid()) = user_id);

drop policy if exists "sac_delete_own" on public.sac;
create policy "sac_delete_own" on public.sac
  for delete to authenticated
  using ((select auth.uid()) = user_id);
