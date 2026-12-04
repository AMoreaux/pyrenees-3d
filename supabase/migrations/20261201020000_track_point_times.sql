-- Pyrénées 3D: time of each track point (US-13).
--
-- Apply after 20261201000000_tracks.sql (SQL editor or `supabase db push`).
-- Re-runnable. Adds one nullable column: no data change, no policy change
-- (the owner-only RLS policies of public.tracks cover it as they are).
--
-- The client tolerates the absence of this column: when PostgREST answers
-- PGRST204 ("Could not find the 'point_times' column"), it sends the same
-- upsert again without point_times, so sync keeps working until this file
-- is applied.

alter table public.tracks add column if not exists point_times jsonb;

comment on column public.tracks.point_times is
  'Time of each point, an array parallel to geometry.coordinates: one array '
  'per line, one value per point, in seconds since 1970-01-01 00:00 UTC; '
  'null for a point without <time> in the GPX. The whole column is null when '
  'the track has no times.';
