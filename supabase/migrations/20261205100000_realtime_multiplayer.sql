-- US-24 « Multijoueur simple »: Realtime Authorization for the one private
-- channel `monde-maladeta`.
--
-- The client joins with `supabase.channel('monde-maladeta', { config: {
-- private: true } })`. Realtime then checks these RLS policies on
-- `realtime.messages` when a client joins the channel and when its JWT is
-- refreshed (not on every message; the check is a query that is rolled
-- back, nothing is stored):
--   * SELECT = receive, INSERT = send;
--   * `realtime.messages.extension` is 'broadcast' (positions) or
--     'presence' (who is online, and the account's first name);
--   * `realtime.topic()` is the channel name.
--
-- Signed-in accounts (`authenticated`) receive and send both Broadcast and
-- Presence. Visitors (`anon`, the publishable key without a session)
-- receive both but may only send Broadcast: they can never write a name in
-- Presence, so a name always comes from an account's JWT (decision 31).
--
-- Row level security is already enabled on `realtime.messages` by Supabase
-- (and `alter table … enable row level security` would fail with 42501, the
-- table belongs to `supabase_realtime_admin`): this file only creates
-- policies. Nothing else is created in the `realtime` schema; no table, no
-- data. Idempotent: every policy is dropped first, so the file can be
-- replayed.
--
-- After applying it, disable « Allow public access » in Realtime Settings
-- so that only private channels (with these policies) are accepted. See
-- docs/supabase-auth.md, section 8.

-- authenticated: receive Broadcast and Presence
drop policy if exists "monde-maladeta: authenticated receive" on realtime.messages;
create policy "monde-maladeta: authenticated receive"
  on realtime.messages
  for select
  to authenticated
  using (
    (select realtime.topic()) = 'monde-maladeta'
    and realtime.messages.extension in ('broadcast', 'presence')
  );

-- authenticated: send Broadcast (positions) and Presence ({ v, prenom, t0 })
drop policy if exists "monde-maladeta: authenticated send" on realtime.messages;
create policy "monde-maladeta: authenticated send"
  on realtime.messages
  for insert
  to authenticated
  with check (
    (select realtime.topic()) = 'monde-maladeta'
    and realtime.messages.extension in ('broadcast', 'presence')
  );

-- anon (visitors): receive Broadcast and Presence
drop policy if exists "monde-maladeta: anon receive" on realtime.messages;
create policy "monde-maladeta: anon receive"
  on realtime.messages
  for select
  to anon
  using (
    (select realtime.topic()) = 'monde-maladeta'
    and realtime.messages.extension in ('broadcast', 'presence')
  );

-- anon (visitors): send Broadcast only, never Presence
drop policy if exists "monde-maladeta: anon send broadcast" on realtime.messages;
create policy "monde-maladeta: anon send broadcast"
  on realtime.messages
  for insert
  to anon
  with check (
    (select realtime.topic()) = 'monde-maladeta'
    and realtime.messages.extension = 'broadcast'
  );
