-- Only daily counts. Keep both outcomes in the same deduplicated batch.
begin;
alter table herisson_analytics.days
    add column handoffs int not null default 0,
    add column handoff_alerts int not null default 0,
    add constraint valid_handoff_alerts check (handoff_alerts between 0 and handoffs);

-- Older clients send neither counter. Preserve the existing RPCs and grants.
create or replace function public.analytics_record(p_owner uuid, p_batch uuid, p_metrics jsonb) returns boolean
language plpgsql security definer set search_path = '' set timezone = 'UTC' as $$
declare
    uid uuid := auth.uid();
    today date := current_date;
    person herisson_analytics.players;
    m record;
    n int;
    scale numeric;
    sampled timestamptz;
begin
    -- p_owner binds a pending batch to the original login, never grants access.
    if p_owner is distinct from uid or not public.analytics_allowed() then return false; end if;
    if p_batch is null or jsonb_typeof(p_metrics) is distinct from 'object'
        or octet_length(p_metrics::text) > 4096 then
        raise exception 'invalid batch' using errcode = '22023';
    end if;
    if exists (select from jsonb_each(p_metrics) where not (
        case
          when key in ('adventure','trail','competition','stories','menu','delay','distance_m','ascent_m','load_ms',
                       'handoffs','handoff_alerts')
            then jsonb_typeof(value) = 'number' and value::text ~ '^[0-9]{1,6}$'
          when key in ('achievement','failed') then jsonb_typeof(value) = 'boolean'
          when key = 'peaks' then jsonb_typeof(value) = 'array'
          else false
        end
    )) then raise exception 'invalid field' using errcode = '22023'; end if;
    select * into m from jsonb_to_record(p_metrics) as v(
        adventure int, trail int, competition int, stories int, menu int, delay int,
        distance_m int, ascent_m int, peaks jsonb, achievement boolean,
        failed boolean, load_ms int, handoffs int, handoff_alerts int
    );
    n := m.adventure + m.trail + m.competition + m.stories + m.menu;
    if n is null or n > 14400 or m.delay > 14400 or m.distance_m is null or m.distance_m > 300000
        or m.ascent_m is null or m.ascent_m > 50000 or m.load_ms > 600000
        or (m.handoffs is null) <> (m.handoff_alerts is null)
        or m.handoffs > 100 or m.handoff_alerts > m.handoffs
        or m.peaks is null or jsonb_array_length(m.peaks) > 100
        or exists (select from jsonb_array_elements(m.peaks)
                   where jsonb_typeof(value) <> 'number' or value::text !~ '^[1-9][0-9]{0,14}$') then
        raise exception 'invalid metrics' using errcode = '22023';
    end if;
    if exists (select from jsonb_array_elements_text(m.peaks) a
        where not exists (select from public.adventure_party_peaks p where p.summit = a.value::bigint))
        then raise exception 'unknown summit' using errcode = '22023'; end if;

    sampled := now() - make_interval(secs => coalesce(m.delay,0));
    insert into herisson_analytics.players (player, joined, seen)
    values (uid, today, sampled - make_interval(secs => n))
    on conflict do nothing;
    select * into person from herisson_analytics.players where player = uid for update;
    insert into herisson_analytics.receipts values (uid, p_batch, today) on conflict do nothing;
    if not found then return true; end if;
    -- Even an uninterrupted 24 h at a 30 s cadence needs only 2,880 batches.
    if exists (select from herisson_analytics.days where player = uid and day = today and batches >= 4000)
        then raise exception 'daily limit' using errcode = '42501'; end if;
    delete from herisson_analytics.receipts where day < today - 1;

    -- Limit overlapping tabs to one second per elapsed second on the server.
    -- A deferred expedition can cover several hours in one delivery.
    if n > 0 then
        scale := least(1, greatest(0, round(extract(epoch from sampled - person.seen))) / n);
        n := round(n * scale);
        m.adventure := floor(m.adventure * scale);
        m.trail := floor(m.trail * scale);
        m.competition := floor(m.competition * scale);
        m.stories := floor(m.stories * scale);
    end if;
    if person.stage = 0 and m.load_ms is not null then person.stage := 1; end if;
    if person.stage = 1 and m.distance_m > 0 then person.stage := 2; end if;
    if person.stage = 2 and m.achievement then person.stage := 3; end if;
    if person.stage = 3 and jsonb_array_length(m.peaks) > 0 then person.stage := 4; end if;
    -- Keep only the three cohort flags and cumulative community counters
    -- once a day leaves the dashboard window.
    update herisson_analytics.players set
        seen = greatest(sampled, seen), stage = person.stage,
        return_days = case when today - joined in (1,7,30) and not (today - joined = any(return_days))
                           then array_append(return_days, today - joined) else return_days end,
        distance_m = distance_m + m.distance_m, ascent_m = ascent_m + m.ascent_m,
        summits = summits + jsonb_array_length(m.peaks),
        aneto = aneto + (select count(*) from jsonb_array_elements_text(m.peaks) where value = '4252339778')
    where player = uid;

    insert into herisson_analytics.days as d
        (player, day, seconds, adventure, trail, competition, stories, loads, errors, load_ms,
         distance_m, ascent_m, summits, batches, handoffs, handoff_alerts)
    values (uid, today, n, m.adventure, m.trail, m.competition, m.stories,
        (m.load_ms is not null)::int, coalesce(m.failed,false)::int, coalesce(m.load_ms,0),
        m.distance_m, m.ascent_m, jsonb_array_length(m.peaks), 1,
        coalesce(m.handoffs,0), coalesce(m.handoff_alerts,0))
    on conflict (player, day) do update set
        seconds = d.seconds + excluded.seconds, adventure = d.adventure + excluded.adventure,
        trail = d.trail + excluded.trail, competition = d.competition + excluded.competition,
        stories = d.stories + excluded.stories, loads = d.loads + excluded.loads,
        errors = d.errors + excluded.errors, load_ms = d.load_ms + excluded.load_ms,
        distance_m = d.distance_m + excluded.distance_m, ascent_m = d.ascent_m + excluded.ascent_m,
        summits = d.summits + excluded.summits, batches = d.batches + 1,
        handoffs = d.handoffs + excluded.handoffs, handoff_alerts = d.handoff_alerts + excluded.handoff_alerts;

    delete from herisson_analytics.days where day < today - 29;
    return true;
end $$;

create or replace function public.analytics_dashboard() returns jsonb
language plpgsql stable security definer set search_path = '' set timezone = 'UTC' as $$
declare
    -- This call enforces the same creator check before any dashboard read.
    online_players jsonb := public.analytics_online();
begin
    return (
        with people as (select * from herisson_analytics.included),
        recent as (
            select d.*, p.joined from herisson_analytics.days d join people p using (player)
            where day >= current_date - 29
        ), periods as (
            select k.days, count(distinct player) players, count(*) filter (where joined = day) newcomers,
                coalesce(sum(seconds),0) as seconds,
                jsonb_build_object('adventure',coalesce(sum(adventure),0), 'trail',coalesce(sum(trail),0),
                    'competition',coalesce(sum(competition),0), 'stories',coalesce(sum(stories),0)) modes,
                coalesce(sum(distance_m),0) distance_m, coalesce(sum(ascent_m),0) ascent_m,
                coalesce(sum(summits),0) summits, coalesce(sum(loads),0) loads,
                coalesce(sum(errors),0) errors, coalesce(sum(load_ms),0) load_ms,
                coalesce(sum(handoffs),0) handoffs, coalesce(sum(handoff_alerts),0) handoff_alerts
            from (values (1),(7),(30)) k(days) left join recent on day > current_date - k.days
            group by k.days
        ), daily as (
            select current_date - i as day, count(player) players
            from generate_series(0,29) i left join recent on day = current_date - i group by i
        ), retention as (
            select k.days, count(p.player) eligible, count(*) filter (where k.days = any(p.return_days)) returned
            from (values (1),(7),(30)) k(days)
            left join people p on p.joined + k.days < current_date
            group by k.days
        )
        select jsonb_build_object(
            'as_of', now(),
            'online', jsonb_array_length(online_players),
            'online_players', online_players,
            'periods', (select jsonb_agg(periods order by days) from periods),
            'daily', (select jsonb_agg(daily order by day) from daily),
            'retention', (select jsonb_agg(retention order by days) from retention),
            'funnel', jsonb_build_object('players', count(*), 'world', count(*) filter (where stage >= 1),
                'movement', count(*) filter (where stage >= 2), 'achievement', count(*) filter (where stage >= 3),
                'summit', count(*) filter (where stage >= 4))
        ) from people
    );
end $$;

revoke all on function public.analytics_record(uuid,uuid,jsonb), public.analytics_dashboard() from public, anon;
grant execute on function public.analytics_record(uuid,uuid,jsonb), public.analytics_dashboard() to authenticated;
commit;
