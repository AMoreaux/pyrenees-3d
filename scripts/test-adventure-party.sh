#!/usr/bin/env bash
# Run only against an isolated, temporary local PostgreSQL cluster. No URL,
# credentials, Supabase instance or network listener are needed.
set -euo pipefail
cd "$(dirname "$0")/.."
prefix=$(mktemp -d "${TMPDIR:-/tmp}/advsql.XXXXXX")
unset PGHOST PGHOSTADDR PGPORT PGUSER PGDATABASE PGPASSWORD PGSERVICE PGOPTIONS
trap 'pg_ctl -D "$prefix/db" -m fast -w stop >/dev/null 2>&1 || true; rm -rf "$prefix"' EXIT
initdb -D "$prefix/db" -U test_admin --auth-local=trust --auth-host=reject --no-locale -E UTF8 >/dev/null
pg_ctl -D "$prefix/db" -o "-h '' -k $prefix" -l "$prefix/server.log" -w start >/dev/null
python3 -B scripts/adventure_migrations.py "$prefix"
# In CI, --relay already runs the shared checks whenever --party-only runs.
shared_checks=true
alpine_tools=""
if [[ "${1:-}" == "--party-only" ]]; then
  shared_checks=false
else
  python3 -B scripts/adventure_glacier_grid.py
  alpine_tools=$(python3 -c 'import json
with open("crates/pyren3d-viewer/donnees/catalogue-equipements.v1.json") as f:
    print(json.dumps([{"id": a["id"], "alpinisme": a["alpinisme"]} for a in json.load(f)["articles"] if "alpinisme" in a]))')
fi
psql -X -v shared_checks="$shared_checks" -v alpine_tools="$alpine_tools" \
    -v base="$prefix/base.sql" -v upgrades="$prefix/upgrades.sql" -v ON_ERROR_STOP=1 -h "$prefix" -U test_admin postgres <<'SQL'
create role anon;
create role authenticated;
create schema auth;
create table auth.users(id uuid primary key, email text, email_confirmed_at timestamptz,
    is_anonymous boolean default false, raw_user_meta_data jsonb, deleted_at timestamptz);
create table auth.identities(user_id uuid, provider text);
create function auth.uid() returns uuid language sql as
  'select current_setting(''request.jwt.claim.sub'', true)::uuid';
insert into auth.users values ('00000000-0000-0000-0000-000000000001'),
    ('00000000-0000-0000-0000-000000000002'), ('00000000-0000-0000-0000-000000000003');
insert into auth.identities values
    ('00000000-0000-0000-0000-000000000001','custom:strava'),
    ('00000000-0000-0000-0000-000000000002','custom:coros'),
    ('00000000-0000-0000-0000-000000000003','email');

create schema realtime;
create function realtime.topic() returns text language sql as 'select null::text';
create table realtime.messages(extension text, topic text);
\i :base

insert into auth.users select ('00000000-0000-0000-0000-'||lpad(i::text,12,'0'))::uuid
   from generate_series(4,5) i;
insert into auth.identities select id,'custom:coros' from auth.users;
insert into public.adventure_seats select row_number() over () - 1,id,id::text,id,now()+interval '60 minutes' from auth.users;
insert into public.adventure_saves(owner_id,adventure_id,revision,write_id,payload)
    select id,id,1,gen_random_uuid(),jsonb_build_object('avatar',jsonb_build_object('id',id),
        'runner','{}'::jsonb,'simulation','{"seed":18446744073709551615}'::jsonb,
        'pack',jsonb_build_object('light',1,'busy',0,'stock',
          '{"baudrier":{"slot":"worn","carried":1,"total":1},"frontale-compacte":{"slot":"worn","carried":1,"charge":200,"total":1}}'::jsonb ||
          case when right(id::text,1)='1' then '{
            "corde-30":{"carried":1,"slot":"hand","total":1},
            "clif-bar-chocolate-chip":{"carried":1,"slot":"bag","total":1},
            "salomon-soft-flask-500-42":{"slot":"pocket","carried":1,"total":1,"water_ml":350}
          }'::jsonb else '{"salomon-soft-flask-500-42":{"carried":1,"total":1,"water_ml":100,"slot":"pocket"}}'::jsonb end
          ))::text from auth.users;

\i :upgrades
\if :shared_checks
\i scripts/test-adventure-glacier.sql

-- Upgrade an existing save, then check personal equipment without changing the fixtures.
begin;
do $$
declare
    player uuid := '00000000-0000-0000-0000-000000000001';
    gear jsonb := '{"baudrier-club":{"slot":"worn","carried":1},
        "corde-legere":{"slot":"bag","carried":1},
        "frontale-sprint":{"slot":"worn","charge":10,"carried":1}}';
begin
    if not exists(select from public.adventure_saves where owner_id=player and
        party_harness and party_rope and party_lit) then raise exception 'Lost legacy gear'; end if;
    update public.adventure_saves set payload=jsonb_set(payload::jsonb,'{pack,stock}',gear)::text
        where owner_id=player;
    if not exists(select from public.adventure_saves where owner_id=player and
        party_harness and party_rope and party_lit) then raise exception 'Personal gear missing'; end if;
    gear := '{"baudrier-leger":{"slot":"reserve","carried":0},
        "corde-club":{"slot":"reserve","carried":0},
        "frontale-sprint":{"slot":"worn","charge":0,"carried":1}}';
    update public.adventure_saves set payload=jsonb_set(payload::jsonb,'{pack,stock}',gear)::text
        where owner_id=player;
    if exists(select from public.adventure_saves where owner_id=player and
        (party_harness or party_rope or party_lit)) then raise exception 'Inactive gear counted'; end if;
end $$;
rollback;
\endif

create function public.avatar(i integer) returns uuid language sql immutable as $$
 select ('00000000-0000-0000-0000-'||lpad(i::text,12,'0'))::uuid
$$;
create function public.step(i integer,op text default 'ping',target integer default null,
    nonce uuid default null, revision integer default null, item text default null,
    x float default 3300, y float default -3205, minimum integer default 1)
returns jsonb language plpgsql as $$
begin
    perform set_config('request.jwt.claim.sub',avatar(i)::text,true);
    return public.adventure_party(avatar(i),avatar(i),
       jsonb_build_object('x',x+i,'y',y,'summit','sommet:node/4252339778','harness',true,'rope',1,'gate',jsonb_build_object('minimum',minimum)),
       jsonb_build_object('op',op,'target',avatar(target),'nonce',nonce,'revision',revision,'item',item,'container',item));
end $$;

\if :shared_checks
\i scripts/test-adventure-relay.sql
\endif
\i supabase/migrations/20261226090000_analytics.sql
\i supabase/migrations/20261226100427_analytics_collection.sql
\i supabase/migrations/20261226135656_analytics_handoffs.sql
\if :shared_checks
\i scripts/test-analytics.sql
\endif
SQL
if [[ "${1:-}" == "--relay" ]]; then
  (cd multiplayer && node build-terrain.mjs --check && HERISSON_TEST_SOCKET="$prefix" node --test worker.test.mjs journal.test.mjs)
  exit
fi
psql -X -v ON_ERROR_STOP=1 -h "$prefix" -U test_admin postgres <<'SQL'

-- Expedition consent and completion do not need a technical rope.
begin;
create function public.trip_step(i integer, op text, trip text default null,
    room text default 'refuge:way/1', quest text default '', successes int default 7)
returns jsonb language plpgsql as $$
begin
    perform set_config('request.jwt.claim.sub',avatar(i)::text,true);
    return public.adventure_party(avatar(i),avatar(i),
       jsonb_build_object('x',3300+i,'y',-3205,'room',room,'quest',quest,'available',true,
           'success',jsonb_build_array(successes,'sommet:node/42'),'gate','{"minimum":1}'::jsonb),
       jsonb_build_object('op',op,'goal','sommet:node/42','trip',trip));
end $$;
set local role authenticated;
do $$
declare
    invitation uuid:=gen_random_uuid();
    trip text;
    next_trip text;
    r jsonb;
begin
    assert not has_function_privilege('authenticated','public.adventure_party_step(uuid,uuid,jsonb,jsonb)','execute');
    assert not has_table_privilege('authenticated','public.adventure_expeditions','select');
    begin
        perform trip_step(1,'propose',null,null);
        assert false;
    exception when raise_exception then assert sqlerrm like 'Choisis%'; end;
    trip := trip_step(1,'propose')#>>'{expedition,id}';
    perform step(1,'invite',2,invitation);
    perform set_config('request.jwt.claim.sub',avatar(3)::text,true);
    assert public.adventure_party(avatar(3),avatar(3),'{"x":3303,"y":-3205,"room":"refuge:way/1"}',
        jsonb_build_object('op','preview','nonce',invitation,'sender',avatar(1)))->>'invitedGoal' is null;
    perform set_config('request.jwt.claim.sub',avatar(2)::text,true);
    assert public.adventure_party(avatar(2),avatar(2),'{"x":3302,"y":-3205,"room":"refuge:way/1"}',
        jsonb_build_object('op','preview','nonce',invitation,'sender',avatar(1)))->>'invitedGoal'='sommet:node/42';
    perform step(2,'accept',null,invitation);
    perform trip_step(1,'ready',trip);
    begin
        perform trip_step(2,'cancel',trip);
        assert false;
    exception when raise_exception then assert sqlerrm like 'Action réservée%'; end;
    begin
        perform trip_step(2,'ready',trip,'refuge:way/2');
        assert false;
    exception when raise_exception then assert sqlerrm like 'Rejoins%'; end;
    begin
        perform trip_step(2,'ready',trip,'refuge:way/1','autre');
        assert false;
    exception when raise_exception then assert sqlerrm like 'Rejoins%'; end;
    perform trip_step(2,'ready',trip);
    perform trip_step(2,'ping',null,null);
    begin
        perform trip_step(1,'launch',trip);
        assert false;
    exception when raise_exception then assert sqlerrm like 'Attends%'; end;
    perform trip_step(2,'ready',trip);
    begin
        perform trip_step(2,'launch',trip);
        assert false;
    exception when raise_exception then assert sqlerrm like 'Seul%'; end;
    r := trip_step(1,'launch',trip);
    assert r#>>'{expedition,phase}'='live' and r->>'confirmed'='false';
    perform trip_step(1,'ping',null,null,'sommet:node/42');
    perform trip_step(2,'ping',null,null,'sommet:node/42');
    r := trip_step(2,'ping',null,null,'',8);
    assert r#>>'{expedition,phase}'='live' and r#>>array['expedition','states',avatar(2)::text]='arrived';
    r := trip_step(1,'ping',null,null,'',8);
    assert r#>>'{expedition,phase}'='done' and r->>'receipt' is null;
    perform trip_step(1,'cancel',trip);
    next_trip := trip_step(1,'propose')#>>'{expedition,id}';
    begin
        perform trip_step(2,'ready',trip);
        assert false;
    exception when raise_exception then assert sqlerrm like 'Cette%'; end;
    perform trip_step(1,'ready',next_trip);
    perform trip_step(2,'ready',next_trip);
    perform trip_step(1,'launch',next_trip);
    perform trip_step(1,'ping',null,null,'sommet:node/42');
    r := trip_step(1,'ping',null,null);
    assert r#>>'{expedition,phase}'='interrupted';
    perform trip_step(1,'cancel',next_trip);
    trip := trip_step(1,'propose')#>>'{expedition,id}';
    perform trip_step(1,'ready',trip);
    perform trip_step(2,'ready',trip);
    perform trip_step(1,'launch',trip);
    begin
        perform step(1,'invite',3,gen_random_uuid());
        assert false;
    exception when raise_exception then assert sqlerrm like 'Le groupe est déjà parti%'; end;
    perform trip_step(2,'decline',trip);
    perform trip_step(1,'cancel',trip);
    invitation := gen_random_uuid();
    perform step(1,'invite',3,invitation);
    perform step(3,'accept',null,invitation);
    trip := trip_step(1,'propose')#>>'{expedition,id}';
    for i in 1..3 loop perform trip_step(i,'ready',trip); end loop;
    perform trip_step(1,'launch',trip);
    for i in 1..3 loop
        r := trip_step(i,'ping',null,'refuge:way/1','sommet:node/42');
        assert r#>>array['expedition','states',avatar(i)::text]='hut';
    end loop;
    perform trip_step(3,'ping',null,null);
    r := trip_step(3,'ping',null,null,'sommet:node/42');
    assert r#>>'{expedition,phase}'='live' and r#>>array['expedition','states',avatar(3)::text]='withdrawn';
    perform trip_step(1,'ping',null,null,'',8);
    r := trip_step(2,'ping',null,null,'',8);
    assert r#>>'{expedition,phase}'='done';
    perform trip_step(1,'cancel',trip);
    trip := trip_step(1,'propose')#>>'{expedition,id}';
    for i in 1..3 loop perform trip_step(i,'ready',trip); end loop;
    perform trip_step(1,'launch',trip);
    perform step(3,'leave');
    r := trip_step(1,'ping');
    assert r#>>'{expedition,phase}'='live';
    perform step(1,'leave');
    r := trip_step(2,'ping');
    assert r#>>'{expedition,phase}'='interrupted' and r->>'leader'=avatar(2)::text;
    perform step(2,'leave');
end $$;
reset role;
do $$ begin assert not exists(select from public.adventure_expeditions); end $$;
rollback;

set role authenticated;
do $$
declare
    invitation uuid:=gen_random_uuid();
    offer uuid:=gen_random_uuid();
    r jsonb;
begin
    perform set_config('request.jwt.claim.sub',avatar(1)::text,true);
    begin
        perform public.adventure_sync(avatar(1),1,avatar(1),gen_random_uuid(),
            jsonb_build_object('avatar',jsonb_build_object('id',avatar(2)),'runner','{}'::jsonb,
                 'simulation','{}'::jsonb)::text);
        raise exception 'avatar swapped without replacement';
    exception when raise_exception then
        assert sqlerrm like 'Ce personnage%';
    end;
    perform step(1,'invite',2,invitation);
    perform step(2,'accept',null,invitation);
    assert not (step(1,'tie')->>'confirmed')::boolean;
    assert (step(2,'tie')->>'confirmed')::boolean;
    perform step(1,'food',2,offer,1,'clif-bar-chocolate-chip');
    perform step(2,'accept',null,offer,1);
    perform step(2,'accept',null,offer,1);
    assert public.adventure_sync(avatar(2))->>'revision'='2';
end $$;
reset role;
do $$
declare
    a uuid:=gen_random_uuid();
    b uuid:=gen_random_uuid();
    c uuid:=gen_random_uuid();
    bridge uuid:=gen_random_uuid();
    bar uuid:=gen_random_uuid();
    water uuid:=gen_random_uuid();
    rope uuid:=gen_random_uuid();
    leader uuid:=gen_random_uuid();
    r jsonb;
    bottle text:='salomon-soft-flask-500-42';
    stale text;
begin
    -- A response lost after commit cannot create a second ration. The old
    -- client cannot undo the transaction by choosing its local checkpoint.
    assert (select payload::jsonb#>'{pack,stock,clif-bar-chocolate-chip}' is null
        from public.adventure_saves where owner_id=avatar(1));
    assert (select payload::jsonb#>>'{pack,stock,clif-bar-chocolate-chip,total}'='1'
        from public.adventure_saves where owner_id=avatar(2));
    select payload into stale from public.adventure_saves where owner_id=avatar(1);
    perform step(1,'food',2,bar,2,'clif-bar-chocolate-chip');
    begin
        perform step(2,'accept',null,bar,2);
        raise exception 'last ration was duplicated';
    exception when raise_exception then
        assert sqlerrm like 'Ration indisponible%';
    end;
    perform step(1,'water',2,water,2,bottle);
    begin
        perform step(2,'accept',null,water,1,bottle);
        raise exception 'old recipient revision';
    exception when raise_exception then
        assert sqlerrm like 'La partie a changé%';
    end;
    perform step(2,'accept',null,water,2,bottle);
    perform step(2,'accept',null,water,2,bottle);
    assert (select payload::jsonb#>>'{pack,stock,salomon-soft-flask-500-42,water_ml}'='200'
        from public.adventure_saves where owner_id=avatar(1));
    assert (select payload::jsonb#>>'{pack,stock,salomon-soft-flask-500-42,water_ml}'='250'
        from public.adventure_saves where owner_id=avatar(2));
    perform step(1);
    begin
        perform public.adventure_sync(avatar(1),3,avatar(1),gen_random_uuid(),stale);
        raise exception 'stale client overwrite';
    exception when raise_exception then
        assert sqlerrm like 'Reprends la version%';
    end;
    perform step(1,'rope',2,rope,3,'corde-30');
    perform step(2,'accept',null,rope,3);
    assert (select count(*)=1 from public.adventure_saves where payload::jsonb#>>'{pack,loan}'='lent');
    assert (select sum((payload::jsonb#>>'{pack,stock,corde-30,carried}')::int)=1
        from public.adventure_saves);
    assert (select payload::jsonb#>>'{simulation,seed}'='18446744073709551615'
        from public.adventure_saves where owner_id=avatar(1));
    begin
        perform public.adventure_sync(avatar(2),4,gen_random_uuid(),gen_random_uuid(),stale,true);
        raise exception 'character replaced during a loan';
    exception when raise_exception then
        assert sqlerrm like 'Restitue la corde%';
    end;

    perform step(1,'invite',3,a);
    perform step(3,'accept',null,a);
    update public.adventure_saves set payload=(payload::jsonb #- '{pack,stock,baudrier}')::text where owner_id=avatar(3);
    begin
        perform step(3,'tie');
        raise exception 'claimed harness';
    exception when raise_exception then
        assert sqlerrm like 'Équipe un baudrier%';
    end;
    update public.adventure_saves set payload=jsonb_set(payload::jsonb,'{pack,stock,baudrier}',
             '{"slot":"worn","carried":1,"total":1}')::text where owner_id=avatar(3);
    assert (step(3,'tie')->>'confirmed')::boolean;
    perform step(1,'invite',4,b);
    perform step(4,'accept',null,b);
    assert (step(4,'tie')->>'confirmed')::boolean;
    begin
        perform step(1,'invite',5,c);
        raise exception 'fifth player';
    exception when raise_exception then
        assert sqlerrm like 'Partenaire indisponible%';
    end;
    perform step(1,'leader',2,leader);
    assert step(2,'accept',null,leader)->>'leader'=avatar(2)::text;
    update public.adventure_party_members set seen=clock_timestamp()-interval '179 seconds' where avatar=avatar(2);
    assert (step(1)->>'paused')::boolean;
    assert (step(2)->>'confirmed')::boolean;
    update public.adventure_party_members set seen=clock_timestamp()-interval '180 seconds' where avatar=avatar(2);
    r:=step(1);
    assert not (r->>'paused')::boolean and not (r->>'confirmed')::boolean;
    assert jsonb_array_length(r->'members')=3;
    assert jsonb_array_length(step(2)->'members')=0;
    assert (select payload::jsonb#>>'{pack,stock,corde-30,slot}'='reserve' from public.adventure_saves where owner_id=avatar(1));
    assert (select payload::jsonb#>'{pack,stock,corde-30}' is null from public.adventure_saves where owner_id=avatar(2));
    assert (select revision=5 from public.adventure_saves where owner_id=avatar(1));
    assert (select revision=5 from public.adventure_saves where owner_id=avatar(2));
    update public.adventure_saves set payload=(jsonb_set(payload::jsonb,
        '{pack,stock,corde-30}','{"carried":1,"total":1,"slot":"hand"}'))::text where owner_id=avatar(1);
    perform step(4,'leave');
    perform step(3,'leave');
    perform step(1,'invite',2,bridge);
    perform step(2,'accept',null,bridge);
    assert (step(2,'tie')->>'confirmed')::boolean;
    assert (step(1,'ping',null,null,null,null,3300,-3205,3)->>'minimum')='3';
    assert (step(1)->>'minimum')='1';
end $$;

-- Use the private SQL clock to exercise exactly 60 and 61 s without a real
-- minute-long pause. No game RPC permits choosing the current time.
do $$
declare
    pos integer;
    r jsonb;
    receipt uuid;
begin
    for pos in 3302..3410 by 4 loop
        perform step(1,x=>pos);
        perform step(2,x=>pos);
    end loop;
    assert (select count(*)=1 from public.adventure_party_summits where owners=members);
    perform step(1,x=>3410);
    assert (select count(*)=1 from public.adventure_party_summits);
    update public.adventure_party_members set arrived='2026-01-01'::timestamptz,receipt=null;
    update public.adventure_party_members set arrived=arrived+interval '61 seconds' where avatar=avatar(2);
    assert step(2,x=>3410)->>'receipt' is null;
    update public.adventure_party_members set arrived=arrived-interval '1 second' where avatar=avatar(2);
    receipt:=(step(2,x=>3410)->>'receipt')::uuid;
    assert receipt is not null;
    assert (step(1,x=>3410)->>'receipt')::uuid=receipt;
    update public.adventure_party_members set seen=clock_timestamp()-interval '5 seconds' where avatar=avatar(2);
    assert step(1,x=>3410)->>'receipt' is null;
    assert step(2,x=>3410)->>'receipt' is null;
    assert (step(1,x=>3410)->>'receipt')::uuid<>receipt;
end $$;

set role authenticated;
do $$
begin
    begin
        perform 1 from public.adventure_party_summits;
        raise exception 'direct access';
    exception when insufficient_privilege then null;
    end;
    begin
        perform set_config('request.jwt.claim.sub',avatar(1)::text,true);
        perform public.adventure_party(avatar(2),avatar(2),'{"x":0,"y":0}');
        raise exception 'cross-seat read';
    exception when insufficient_privilege then null;
    end;
end $$;
reset role;
do $$
declare
    r record;
    a uuid;
    loan uuid;
begin
    -- Real UTC instants corresponding to Aug 10 at 11:00, Jan 10 at
    -- 11:00 and Aug 10 at midnight in the shared adventure calendar.
    set local timezone = 'Pacific/Auckland';
    assert (select count(*)=19 from public.adventure_ice);
    assert (select count(*)=5 from public.adventure_party_peaks where gate>=25);
    assert not has_table_privilege('authenticated','public.adventure_ice','select');
    assert not has_function_privilege('authenticated',
        'public.adventure_gate(point,point,timestamptz,boolean,boolean)','execute');
    select * into r from public.adventure_gate(point(3664,-3410),point(3665,-3409),
        '2026-12-29 09:50Z',false,true);
    assert r.required=2 and r.allowed;
    -- The endpoints lie outside Corredor Estasen. Check the intermediate steps.
    select * into r from public.adventure_gate(point(3250,-3214),point(3305,-3214),
        '2026-11-24 01:50Z',false,true);
    assert r.required=2 and not r.allowed, row_to_json(r)::text;
    select * into r from public.adventure_gate(point(3200,-2400),point(3204,-2400),
        '2026-11-24 01:50Z',false,true);
    assert r.required=2 and not r.allowed, row_to_json(r)::text;
    select * into r from public.adventure_gate(point(3200,-2400),point(3204,-2400),
        '2026-12-29 09:50Z',true,false);
    assert r.required=2 and r.allowed;
    select * into r from public.adventure_gate(point(3390,-3205),point(3394,-3205),
        '2026-12-29 08:00Z',true,false);
    assert r.required=2 and not r.allowed;
    select * into r from public.adventure_gate(point(3070,-2879),point(3090,-2879),
        '2026-12-29 09:50Z',false,true);
    assert r.required=1 and not r.allowed;

    -- 22:00 UTC on the real launch day is noon on June 26 in game.
    select * into r from public.adventure_gate(point(3390,-3205),point(3394,-3205),
        '2026-12-21 22:00Z',true,false);
    assert r.allowed;
    -- A client claiming "solo, no gear" must neither lower the threshold
    -- nor allow a glacier crossing without the actual saved tools.
    perform step(1,'leave',x=>3410);
    perform step(2,'leave',x=>3410);
    a:=gen_random_uuid();
    perform step(1,'invite',2,a,x=>3200,y=>-2400);
    perform step(2,'accept',null,a,x=>3200,y=>-2400);
    assert (select bool_and(minimum>=2 and not equipped) from public.adventure_party_members);
    -- Committed positions, including reconnection and repeated pings, are authoritative.
    perform step(1,x=>3202,y=>-2400);
    assert (select ice_m=2 and ice_id=49571192 from public.adventure_party_members where owner_id=avatar(1));
    update public.adventure_party_members set seen=clock_timestamp()-interval '4 seconds' where owner_id=avatar(1);
    perform step(1,x=>3202,y=>-2400);
    assert (select denied_from ~= point(3201,-2400) from public.adventure_party_members where owner_id=avatar(1));
    perform step(1,x=>3200,y=>-2400);
    assert (select denied_from is null from public.adventure_party_members where owner_id=avatar(1));
    assert (select ice_m=4 from public.adventure_party_members where owner_id=avatar(1));
    perform step(1,'leave',x=>3200,y=>-2400);
    perform step(2,'leave',x=>3200,y=>-2400);

    -- Missing, borrowed or substituted identities cannot stand in for
    -- the two distinct saved members of the group.
    a:=gen_random_uuid();
    perform step(1,'invite',2,a);
    perform step(2,'accept',null,a);
    loan:=gen_random_uuid();
    perform step(1,'rope',2,loan,5,'corde-30');
    update public.adventure_party_members set avatar=avatar(3) where owner_id=avatar(1);
    update public.adventure_party_offers set sender=avatar(3) where nonce=loan;
    begin
        perform step(2,'accept',null,loan,5);
        raise exception 'reassigned sender';
    exception when raise_exception then
        assert sqlerrm like 'La partie a changé%';
    end;
    update public.adventure_party_members set avatar=avatar(1) where owner_id=avatar(1);
    update public.adventure_party_offers set sender=avatar(1) where nonce=loan;
    perform step(2,'accept',null,loan,5);

    -- Simulate deletion of the carrier, then of the lender on another
    -- pair. The survivor is unlocked, and an unrelated party stays live.
    a:=gen_random_uuid();
    perform step(3,'invite',4,a);
    perform step(4,'accept',null,a);
    delete from auth.users where id=avatar(2);
    assert (select payload::jsonb#>>'{pack,stock,corde-30,slot}'='reserve' and
            payload::jsonb#>>'{pack,loan}' is null from public.adventure_saves where owner_id=avatar(1));
    assert (select settled is not null from public.adventure_party_offers where nonce=loan);
    assert jsonb_array_length(step(3)->'members')=2;
    update public.adventure_saves set payload=jsonb_set(payload::jsonb,'{pack,stock,corde-30}',
        '{"carried":1,"slot":"hand","total":1}')::text where owner_id=avatar(3);
    loan:=gen_random_uuid();
    perform step(3,'rope',4,loan,1,'corde-30');
    perform step(4,'accept',null,loan,1);
    delete from auth.users where id=avatar(3);
    assert (select payload::jsonb#>'{pack,stock,corde-30}' is null and
            payload::jsonb#>>'{pack,loan}' is null from public.adventure_saves where owner_id=avatar(4));
    assert (select settled is not null from public.adventure_party_offers where nonce=loan);
    assert jsonb_array_length(step(1)->'members')=1;
end $$;
SQL
