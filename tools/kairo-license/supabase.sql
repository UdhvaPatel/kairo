-- Kairo usage service (ADR-0022). Paste into the Supabase SQL editor once, in a new project.
--
-- What it stores: per installation a random install id, the licence key's id, plan and app
-- version, and (only for users who opted in) weekly counters. Never content, file names,
-- questions or answers: the report function accepts nothing else.
--
-- Who can do what:
--   * the app holds the project's public anon key, which can ONLY call report(); it can't
--     read or change the tables (no table grants, row-level security on, no policies);
--   * the founder's dashboard (`kairo-license dashboard`) reads with the service-role key,
--     kept in an environment variable on the founder's computer, never in the app or repo.

create table if not exists public.installs (
  install_id text primary key check (install_id ~ '^[0-9a-f]{32}$'),
  licence_id text not null check (licence_id ~ '^lic_[0-9a-f]{12}$'),
  plan text not null,
  version text not null,
  first_seen timestamptz not null default now(),
  last_seen timestamptz not null default now()
);

create table if not exists public.usage_weekly (
  install_id text not null references public.installs (install_id) on delete cascade,
  licence_id text not null check (licence_id ~ '^lic_[0-9a-f]{12}$'),
  week date not null,
  counts jsonb not null,
  received_at timestamptz not null default now(),
  primary key (install_id, week)
);

-- Safe to re-run: projects set up with the first version of this script gain the column.
alter table public.usage_weekly add column if not exists licence_id text;
update public.usage_weekly w set licence_id = i.licence_id
  from public.installs i
  where w.licence_id is null and i.install_id = w.install_id;

alter table public.installs enable row level security;
alter table public.usage_weekly enable row level security;
revoke all on public.installs, public.usage_weekly from anon, authenticated;

-- The only entry point for the app. Validates everything; keeps only known counters.
create or replace function public.report(payload jsonb)
returns jsonb
language plpgsql
security definer
set search_path = public
as $$
declare
  kind text := payload ->> 'kind';
  iid text := payload ->> 'install';
  lic text := payload ->> 'licence';
  pl text := payload ->> 'plan';
  ver text := left(coalesce(payload ->> 'version', ''), 20);
  wk date;
  c jsonb := '{}'::jsonb;
  k text;
  n numeric;
begin
  if iid is null or iid !~ '^[0-9a-f]{32}$'
     or lic is null or lic !~ '^lic_[0-9a-f]{12}$'
     or pl is null or pl not in ('starter', 'plus', 'pro', 'beta', 'free', 'teams', 'enterprise')
     or kind is null or kind not in ('activation', 'weekly') then
    raise exception 'invalid report';
  end if;

  insert into installs (install_id, licence_id, plan, version)
  values (iid, lic, pl, ver)
  on conflict (install_id) do update
    set licence_id = excluded.licence_id, plan = excluded.plan,
        version = excluded.version, last_seen = now();

  if kind = 'weekly' then
    wk := (payload ->> 'week')::date;
    if wk is null or extract(isodow from wk) <> 1 or wk > current_date or wk < current_date - 400 then
      raise exception 'invalid week';
    end if;
    foreach k in array array['searches', 'asks_cloud', 'asks_local', 'opens',
                             'files_read', 'ktokens_read', 'limit_reached', 'engine_downloads'] loop
      if jsonb_typeof(payload -> 'counts' -> k) = 'number' then
        n := (payload -> 'counts' ->> k)::numeric;
        c := c || jsonb_build_object(k, least(greatest(floor(n), 0), 1000000)::bigint);
      end if;
    end loop;
    insert into usage_weekly (install_id, licence_id, week, counts)
    values (iid, lic, wk, c)
    on conflict (install_id, week) do update
      set licence_id = excluded.licence_id, counts = excluded.counts, received_at = now();
  end if;

  return jsonb_build_object('ok', true);
end;
$$;

revoke all on function public.report(jsonb) from public;
grant execute on function public.report(jsonb) to anon;
