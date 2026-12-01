-- US-10 personal photos: metadata table and private Storage bucket.
--
-- Supabase becomes the source of truth for photos once the account (US-13)
-- exists; IndexedDB stays the offline cache and the store for local,
-- never-synced imports. Nothing writes to this table yet: the viewer's
-- Supabase adapter is an unwired stub. Column names match `SupabasePhotoRow`
-- in crates/pyren3d-terrain/src/photo_store.rs (a unit test checks them).
--
-- Files live in the private bucket `photos`, under a folder named after the
-- owner's uuid: `<owner>/<id>.jpg` for the original and `<owner>/<id>_thumb.jpg`
-- for the thumbnail. The same rule is enforced twice: by a check constraint
-- on `storage_path` and by the Storage policies below.
-- Reused by US-14 (Google Photos): `source = 'google_photos'` and
-- `placement_source = 'google_photos'`.

create table if not exists public.photos (
  id uuid primary key default gen_random_uuid(),
  owner uuid not null default auth.uid() references auth.users (id) on delete cascade,
  storage_path text not null,
  thumb_path text,
  file_name text check (file_name is null or char_length(file_name) <= 255),
  mime_type text check (mime_type is null or mime_type in ('image/jpeg', 'image/png', 'image/webp')),
  size_bytes bigint check (size_bytes is null or size_bytes between 0 and 26214400),
  width integer check (width is null or width > 0),
  height integer check (height is null or height > 0),
  taken_at timestamptz,
  lon double precision check (lon is null or lon between -180 and 180),
  lat double precision check (lat is null or lat between -90 and 90),
  alt double precision,
  placement_source text check (placement_source in ('exif', 'manual', 'google_photos')),
  near_summit_osm_id bigint,
  source text not null default 'upload' check (source in ('upload', 'google_photos')),
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  constraint photos_storage_path_in_owner_folder
    check (storage_path like owner::text || '/%'),
  constraint photos_thumb_path_in_owner_folder
    check (thumb_path is null or thumb_path like owner::text || '/%')
);

comment on table public.photos is
  'Personal photos (local upload, later Google Photos). One row per photo; the files are in the private storage bucket photos. Owner-only via RLS.';
comment on column public.photos.alt is
  'GPS altitude from EXIF, or the heightmap altitude under a hand-placed pin. Display only: the pin sits on the terrain.';
comment on column public.photos.near_summit_osm_id is
  'OSM node id of the catalogue summit within 500 m, when there is one.';

create index if not exists photos_owner_created_idx
  on public.photos (owner, created_at desc);

-- Keep updated_at current on every update.
create or replace function public.photos_touch_updated_at()
returns trigger
language plpgsql
set search_path = ''
as $$
begin
  new.updated_at := now();
  return new;
end;
$$;

drop trigger if exists photos_touch_updated_at on public.photos;
create trigger photos_touch_updated_at
  before update on public.photos
  for each row execute function public.photos_touch_updated_at();

-- Row level security: a user only sees and changes their own photos.
alter table public.photos enable row level security;

drop policy if exists "photos_select_own" on public.photos;
create policy "photos_select_own" on public.photos
  for select to authenticated
  using (owner = (select auth.uid()));

drop policy if exists "photos_insert_own" on public.photos;
create policy "photos_insert_own" on public.photos
  for insert to authenticated
  with check (owner = (select auth.uid()));

drop policy if exists "photos_update_own" on public.photos;
create policy "photos_update_own" on public.photos
  for update to authenticated
  using (owner = (select auth.uid()))
  with check (owner = (select auth.uid()));

drop policy if exists "photos_delete_own" on public.photos;
create policy "photos_delete_own" on public.photos
  for delete to authenticated
  using (owner = (select auth.uid()));

-- Private bucket: 25 MiB per file, images only.
insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
values ('photos', 'photos', false, 26214400, array['image/jpeg', 'image/png', 'image/webp'])
on conflict (id) do nothing;

-- Storage policies: only the owner's folder, `<uid>/...`, in bucket `photos`.
drop policy if exists "photos_objects_select_own" on storage.objects;
create policy "photos_objects_select_own" on storage.objects
  for select to authenticated
  using (
    bucket_id = 'photos'
    and (storage.foldername(name))[1] = (select auth.uid())::text
  );

drop policy if exists "photos_objects_insert_own" on storage.objects;
create policy "photos_objects_insert_own" on storage.objects
  for insert to authenticated
  with check (
    bucket_id = 'photos'
    and (storage.foldername(name))[1] = (select auth.uid())::text
  );

drop policy if exists "photos_objects_update_own" on storage.objects;
create policy "photos_objects_update_own" on storage.objects
  for update to authenticated
  using (
    bucket_id = 'photos'
    and (storage.foldername(name))[1] = (select auth.uid())::text
  )
  with check (
    bucket_id = 'photos'
    and (storage.foldername(name))[1] = (select auth.uid())::text
  );

drop policy if exists "photos_objects_delete_own" on storage.objects;
create policy "photos_objects_delete_own" on storage.objects
  for delete to authenticated
  using (
    bucket_id = 'photos'
    and (storage.foldername(name))[1] = (select auth.uid())::text
  );
