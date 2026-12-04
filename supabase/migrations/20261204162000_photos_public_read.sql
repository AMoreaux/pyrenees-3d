-- Family album: every visitor can read all photos and their files.
-- Uploads, updates and deletes stay limited to the signed-in owner.

comment on table public.photos is
  'Family photos (local upload). One row per photo; the files are in the public storage bucket photos. Anyone may read; only the owner may write.';

drop policy if exists "photos_select_own" on public.photos;
drop policy if exists "photos_select_all" on public.photos;
create policy "photos_select_all" on public.photos
  for select
  to anon, authenticated
  using (true);

-- Public bucket so /storage/v1/object/public/photos/<path> works without a JWT.
update storage.buckets
set public = true
where id = 'photos';

drop policy if exists "photos_objects_select_own" on storage.objects;
drop policy if exists "photos_objects_select_public" on storage.objects;
create policy "photos_objects_select_public" on storage.objects
  for select
  to anon, authenticated
  using (bucket_id = 'photos');

-- Insert, update and delete policies on public.photos and storage.objects
-- stay owner-only for the authenticated role.
