-- Disposable database from test-adventure-party.sh, no production data.
begin;
set local timezone = 'UTC';
insert into auth.users(id) select ('10000000-0000-0000-0000-00000000000' || i)::uuid
    from generate_series(0,7) i;
insert into auth.identities(user_id, provider)
    select id,'custom:coros' from auth.users where id::text like '10000000-%';
update auth.users set email = 'prive@example.org', raw_user_meta_data =
    jsonb_build_object('full_name', 'Hors dossard', 'pyrenees3d_bib', jsonb_build_object('name',
        case right(id::text,1) when '1' then ' Isard 2675 ' when '2' then 'Gypaète'
        when '3' then 'prive@example.org' when '4' then null when '5' then 'Lynx' end))
    where id::text like '10000000-%';
update auth.users set is_anonymous = true where id = '10000000-0000-0000-0000-000000000007';

-- Collection alone neither grants a reader nor permits publishing. Once
-- assigned, the creator is also excluded from the earlier observations.
savepoint unassigned;
insert into herisson_analytics.settings(enabled) values (true);
do $$ begin
    begin
        update herisson_analytics.settings set publish=true;
        raise exception 'publication without a creator';
    exception when check_violation then null;
    end;
end $$;
set local role authenticated;
set local request.jwt.claim.sub = '10000000-0000-0000-0000-000000000001';
do $$ begin
    assert public.analytics_record('10000000-0000-0000-0000-000000000001',gen_random_uuid(),
        '{"menu":1,"adventure":0,"competition":0,"trail":0,"stories":0,"ascent_m":0,"distance_m":0,"peaks":[]}');
    assert public.analytics_massif() is null;
    begin
        perform public.analytics_dashboard();
        raise exception 'unassigned dashboard readable';
    exception when insufficient_privilege then null;
    end;
end $$;
reset role;
update herisson_analytics.settings set creator='10000000-0000-0000-0000-000000000001';
set local role authenticated;
do $$ begin
    assert not public.analytics_allowed();
    assert public.analytics_dashboard()#>>'{funnel,players}' = '0';
    assert public.analytics_online() = '[]'::jsonb;
end $$;
rollback to unassigned;

insert into herisson_analytics.settings(creator) values ('10000000-0000-0000-0000-000000000000');
insert into herisson_analytics.excluded values ('10000000-0000-0000-0000-000000000006');

set local role anon;
do $$
begin
    assert public.analytics_massif() is null;
    assert not has_function_privilege('public.analytics_record(uuid,uuid,jsonb)', 'execute');
    assert not has_function_privilege('public.analytics_dashboard()', 'execute');
    assert not has_function_privilege('public.analytics_online()', 'execute');
    assert not has_schema_privilege('herisson_analytics', 'usage');
end $$;
reset role;
set local request.jwt.claim.sub = '10000000-0000-0000-0000-000000000001';
do $$ begin assert not public.analytics_allowed(); end $$;
update herisson_analytics.settings set enabled = true, publish = true;

set local role authenticated;
-- A summit before the first achievement counts as a climb, but does not
-- complete the funnel. A subsequent summit completes it without a purchase.
savepoint progression;
do $$
declare
    uid uuid := '10000000-0000-0000-0000-000000000001';
    creator uuid := '10000000-0000-0000-0000-000000000000';
    payload jsonb := '{"menu":0,"adventure":30,"competition":0,"trail":0,"stories":0,"ascent_m":0,"distance_m":0,"peaks":[]}';
    dashboard jsonb;
begin
    assert public.analytics_record(uid, gen_random_uuid(),
        payload || '{"load_ms":1200,"distance_m":70,"peaks":[4252339778]}');
    assert public.analytics_record(uid, gen_random_uuid(), payload || '{"achievement":true}');
    perform set_config('request.jwt.claim.sub', creator::text, true);
    dashboard := public.analytics_dashboard();
    assert dashboard->'funnel' = '{"players":1,"world":1,"movement":1,"achievement":1,"summit":0}';
    assert dashboard#>>'{periods,0,summits}' = '1';
    perform set_config('request.jwt.claim.sub', uid::text, true);
    assert public.analytics_record(uid, gen_random_uuid(), payload || '{"peaks":[4252339778]}');
    perform set_config('request.jwt.claim.sub', creator::text, true);
    assert public.analytics_dashboard()#>>'{funnel,summit}' = '1';
end $$;
rollback to progression;

-- A single delivery carries both counts, including retries and old clients.
savepoint handoffs;
do $$
declare
    uid uuid := '10000000-0000-0000-0000-000000000001';
    batch uuid := gen_random_uuid();
    payload jsonb := '{"menu":0,"adventure":0,"competition":0,"trail":0,"stories":0,"ascent_m":0,"distance_m":0,"peaks":[]}';
    measures jsonb := '{"handoffs":3,"handoff_alerts":1}';
begin
    assert public.analytics_record(uid, batch, payload || measures);
    assert public.analytics_record(uid, batch, payload || measures);
    assert public.analytics_record(uid, gen_random_uuid(), payload || '{"handoffs":1,"handoff_alerts":0}');
    assert public.analytics_record(uid, gen_random_uuid(), payload);
end $$;
reset role;
insert into herisson_analytics.days
    select player, current_date - age, 0,0,0,0,0,0,0,0,0,0,0,1,2,1
    from herisson_analytics.players cross join unnest(array[6,7,30]) age;
set local role authenticated;
set local request.jwt.claim.sub = '10000000-0000-0000-0000-000000000000';
do $$
declare periods jsonb := public.analytics_dashboard()->'periods';
begin
    assert periods @> '[{"days":1,"handoffs":4,"handoff_alerts":1},
                         {"days":7,"handoffs":6,"handoff_alerts":2},
                         {"days":30,"handoffs":8,"handoff_alerts":3}]';
end $$;
reset role;
insert into herisson_analytics.excluded values ('10000000-0000-0000-0000-000000000001');
do $$ begin
    assert public.analytics_dashboard()#>>'{periods,2,handoffs}' = '0';
    assert public.analytics_dashboard()#>>'{periods,2,handoff_alerts}' = '0';
end $$;
rollback to handoffs;

do $$
declare
    uid uuid;
    batch uuid := gen_random_uuid();
    payload jsonb := '{"menu":3,"adventure":27,"competition":0,"trail":0,"stories":0,"load_ms":1200,
        "ascent_m":8,"distance_m":70,"achievement":true,"peaks":[4252339778,4252339778]}';
    bad jsonb;
    dashboard jsonb;
begin
    assert not has_schema_privilege('herisson_analytics', 'usage');
    begin
        perform public.analytics_dashboard();
        raise exception 'non-creator has access';
    exception when insufficient_privilege then null;
    end;
    begin
        perform public.analytics_online();
        raise exception 'non-creator has access to presence';
    exception when insufficient_privilege then null;
    end;
    uid := '10000000-0000-0000-0000-000000000001';
    assert not public.analytics_record(gen_random_uuid(),batch,payload);
    foreach bad in array array['{"gps":[1,2]}'::jsonb, '{"distance_m":-1}', '{"peaks":[2]}',
        '{"handoffs":1}', '{"handoff_alerts":1}', '{"handoffs":1,"handoff_alerts":2}',
        '{"handoffs":101,"handoff_alerts":0}', '{"handoffs":1,"handoff_alerts":-1}',
        '{"handoffs":"1","handoff_alerts":1}', '{"handoffs":1,"handoff_alerts":null}',
        '{"adventure":null}', '{"trail":"0"}', '{"menu":14400}', '{"achievement":"yes"}', '{"purchase":true}'] loop
        begin
            perform public.analytics_record(uid, batch, payload || bad);
            raise exception 'unexpected input accepted %', bad;
        exception when invalid_parameter_value then null;
        end;
    end loop;
    for i in 0..7 loop
        uid := ('10000000-0000-0000-0000-00000000000' || i)::uuid;
        perform set_config('request.jwt.claim.sub', uid::text, true);
        assert public.analytics_allowed() = (i between 1 and 5);
        assert public.analytics_record(uid,batch,payload) = (i between 1 and 5);
        assert public.analytics_record(uid,batch,payload) = (i between 1 and 5);
        if i < 5 then assert public.analytics_massif() is null; end if;
    end loop;
    -- A concurrent tab must not add another 30 seconds.
    uid := '10000000-0000-0000-0000-000000000005';
    perform set_config('request.jwt.claim.sub',uid::text,true);
    assert public.analytics_record(uid,gen_random_uuid(),payload || '{"delay":30,"distance_m":0,"peaks":[],"ascent_m":0}');
    perform set_config('request.jwt.claim.sub','10000000-0000-0000-0000-000000000000',true);
    dashboard := public.analytics_dashboard();
    assert dashboard->'funnel' = '{"players":5,"world":5,"movement":5,"achievement":5,"summit":5}';
    assert dashboard->>'online' = '5';
    assert dashboard->'online_players' = public.analytics_online();
    assert dashboard->'online_players' =
        '["Gypaète","Isard 2675","Joueur sans pseudo","Joueur sans pseudo","Lynx"]'::jsonb;
    assert dashboard::text not like '%example.org%' and dashboard::text not like '%Hors dossard%';
    assert dashboard#>>'{periods,0,newcomers}' = '5';
    assert dashboard#>>'{periods,1,seconds}' = '150';
    assert dashboard#>>'{periods,2,load_ms}' = '7200';
    assert jsonb_array_length(dashboard->'daily') = 30;
    assert dashboard#>>'{daily,29,players}' = '5';
    assert dashboard#>>'{retention,0,eligible}' = '0';
    assert dashboard::text not like '%10000000-%';
end $$;

set local role anon;
do $$ begin
    assert public.analytics_massif() =
        '{"distance_m":350,"ascent_m":40,"summits":10,"aneto":10}'::jsonb;
end $$;
reset role;

-- A completed cohort and a cohort for which J+1 is still in progress.
update herisson_analytics.players set joined = current_date - 31, return_days = '{1,30}', seen = now() - interval '91 seconds'
    where player = '10000000-0000-0000-0000-000000000001';
update herisson_analytics.players set joined = current_date - 1
    where player = '10000000-0000-0000-0000-000000000002';
insert into herisson_analytics.days
    select '10000000-0000-0000-0000-000000000001', current_date - i, 1,1,0,0,0,0,0,0,0,0,0,0
    from unnest(array[31,30,1]) i;
insert into herisson_analytics.excluded values ('10000000-0000-0000-0000-000000000005');
do $$
declare dashboard jsonb := public.analytics_dashboard();
begin
    assert public.analytics_massif() is null;
    assert dashboard->>'online' = '3';
    assert dashboard->'online_players' = '["Gypaète","Joueur sans pseudo","Joueur sans pseudo"]'::jsonb;
    assert dashboard#>>'{periods,1,players}' = '4';
    assert dashboard#>>'{periods,0,newcomers}' = '2';
    assert dashboard->'retention' = '[{"days":1,"eligible":1,"returned":1},
        {"days":7,"eligible":1,"returned":0},{"days":30,"eligible":1,"returned":1}]';
    delete from auth.users where id = '10000000-0000-0000-0000-000000000001';
    assert public.analytics_dashboard()#>>'{funnel,players}' = '3';
end $$;
update herisson_analytics.players set seen = now() - interval '90 seconds'
    where player = '10000000-0000-0000-0000-000000000002';
do $$ begin
    assert public.analytics_online() = '["Joueur sans pseudo","Joueur sans pseudo"]'::jsonb;
    update herisson_analytics.players set seen = now() - interval '2 minutes'
        where right(player::text, 1) in ('3', '4');
    assert public.analytics_online() = '[]'::jsonb;
end $$;
do $$
declare
    uid uuid := '10000000-0000-0000-0000-000000000002';
    payload jsonb := '{"menu":0,"adventure":30,"competition":0,"trail":0,"stories":0,"ascent_m":0,"distance_m":0,"peaks":[]}';
begin
    perform set_config('request.jwt.claim.sub',uid::text,true);
    assert public.analytics_record(uid,gen_random_uuid(),payload || '{"delay":60}');
    assert public.analytics_record(uid,gen_random_uuid(),payload || '{"adventure":60}');
    assert (select return_days from herisson_analytics.players where player = uid) = '{1}';
    assert not exists (select from herisson_analytics.days where day < current_date-29);
    assert (select seconds from herisson_analytics.days where player = uid and day = current_date) = 120;
end $$;
rollback;
