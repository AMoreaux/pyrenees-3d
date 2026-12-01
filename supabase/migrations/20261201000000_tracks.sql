-- US-11 GPX import: table for imported tracks.
--
-- Supabase is the source of truth for tracks once the account (US-13) exists;
-- IndexedDB stays the offline cache and the store for local, never-synced
-- imports. Nothing writes to this table yet: the viewer's Supabase adapter is
-- an unwired stub. Column names match `SupabaseTrackRow` in
-- crates/pyren3d-terrain/src/track_store.rs (a unit test checks them).
--
-- Geometry is a GeoJSON MultiLineString in WGS 84 ([lon, lat]) stored as
-- jsonb, so the table does not need PostGIS. Heights are not stored: the
-- viewer drapes the line on the Copernicus heightmap.

create table if not exists public.tracks (
  id uuid primary key default gen_random_uuid(),
  owner uuid not null default auth.uid() references auth.users (id) on delete cascade,
  name text not null check (char_length(name) between 1 and 200),
  source text not null default 'gpx' check (source in ('gpx', 'strava')),
  original_filename text,
  geometry jsonb not null check (
    geometry ->> 'type' = 'MultiLineString'
    and jsonb_typeof(geometry -> 'coordinates') = 'array'
  ),
  color text not null default '#F0509B' check (color ~ '^#[0-9A-Fa-f]{6}$'),
  visible boolean not null default true,
  distance_m double precision not null default 0 check (distance_m >= 0),
  ascent_m double precision not null default 0 check (ascent_m >= 0),
  descent_m double precision not null default 0 check (descent_m >= 0),
  min_ele_m double precision,
  max_ele_m double precision,
  elevation_source text not null default 'dem' check (elevation_source in ('dem', 'gpx')),
  point_count integer not null default 0 check (point_count >= 0),
  raw_point_count integer not null default 0 check (raw_point_count >= 0),
  segment_count integer not null default 1 check (segment_count >= 0),
  clipped boolean not null default false,
  outside_m double precision not null default 0 check (outside_m >= 0),
  duration_s double precision check (duration_s is null or duration_s >= 0),
  bbox_west double precision,
  bbox_south double precision,
  bbox_east double precision,
  bbox_north double precision,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);

comment on table public.tracks is
  'Imported tracks (GPX, later Strava). One row per <trk>. Owner-only via RLS.';
comment on column public.tracks.geometry is
  'GeoJSON MultiLineString, WGS 84 [lon, lat], clipped to the Maladeta box and simplified (Douglas-Peucker 5 m).';

create index if not exists tracks_owner_created_idx
  on public.tracks (owner, created_at desc);

-- Keep updated_at current on every update.
create or replace function public.tracks_touch_updated_at()
returns trigger
language plpgsql
set search_path = ''
as $$
begin
  new.updated_at := now();
  return new;
end;
$$;

drop trigger if exists tracks_touch_updated_at on public.tracks;
create trigger tracks_touch_updated_at
  before update on public.tracks
  for each row execute function public.tracks_touch_updated_at();

-- Row level security: a user only sees and changes their own tracks.
alter table public.tracks enable row level security;

drop policy if exists "tracks_select_own" on public.tracks;
create policy "tracks_select_own" on public.tracks
  for select to authenticated
  using (owner = (select auth.uid()));

drop policy if exists "tracks_insert_own" on public.tracks;
create policy "tracks_insert_own" on public.tracks
  for insert to authenticated
  with check (owner = (select auth.uid()));

drop policy if exists "tracks_update_own" on public.tracks;
create policy "tracks_update_own" on public.tracks
  for update to authenticated
  using (owner = (select auth.uid()))
  with check (owner = (select auth.uid()));

drop policy if exists "tracks_delete_own" on public.tracks;
create policy "tracks_delete_own" on public.tracks
  for delete to authenticated
  using (owner = (select auth.uid()));
