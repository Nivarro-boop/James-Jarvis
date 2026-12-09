-- James: anonyme Nutzungsstatistik (nur mit Zustimmung in der App).
-- Einmal im SQL-Editor des eingebauten Supabase-Projekts ausführen. Mehrfaches Ausführen schadet nicht.
--
-- Jede Installation meldet einmal pro Tag Zähler wie {"start": 2, "tool:get_weather": 1}.
-- Die Kennung ist eine zufällige UUID ohne Bezug zu Konto, Name oder Gerät.
-- Niemand kann die Tabelle direkt lesen oder schreiben: Die App benutzt nur die beiden Funktionen unten.

create table if not exists public.james_usage (
  install uuid not null,
  day date not null,
  event text not null check (
    event ~ '^(start|turn|provider|tts|tool|tool_error|error|open|learn|voice|feature)(:[a-z0-9_]{1,40})?$'
  ),
  count integer not null check (count between 1 and 100000),
  version text not null default '' check (char_length(version) <= 40),
  os text not null default '' check (char_length(os) <= 20),
  received_at timestamptz not null default now(),
  primary key (install, day, event)
);

create index if not exists james_usage_day on public.james_usage (day, event);

alter table public.james_usage enable row level security;
revoke all on public.james_usage from anon, authenticated;

-- Meldung eines Tages. Gleiche Meldung zweimal überschreibt nur (falls die Antwort unterwegs verloren ging).
-- Ungültige Namen werden übersprungen, nicht gespeichert. Gibt die Zahl gespeicherter Zähler zurück.
create or replace function public.james_usage_report(
  p_install uuid,
  p_day date,
  p_version text,
  p_os text,
  p_counts jsonb
)
returns integer
language plpgsql
security definer
set search_path = ''
as $$
declare
  item record;
  saved integer := 0;
begin
  if p_install is null then
    raise exception 'install fehlt' using errcode = '22023';
  end if;
  if p_day is null or p_day < current_date - 40 or p_day > current_date + 1 then
    raise exception 'Tag außerhalb des Zeitraums' using errcode = '22023';
  end if;
  if p_counts is null or jsonb_typeof(p_counts) <> 'object' then
    raise exception 'Zähler fehlen' using errcode = '22023';
  end if;
  if (select count(*) from jsonb_object_keys(p_counts)) > 300 then
    raise exception 'zu viele Zähler' using errcode = '22023';
  end if;

  for item in select key, value from jsonb_each(p_counts) loop
    if item.key !~ '^(start|turn|provider|tts|tool|tool_error|error|open|learn|voice|feature)(:[a-z0-9_]{1,40})?$'
      or jsonb_typeof(item.value) <> 'number'
      or (item.value)::text::numeric < 1 then
      continue;
    end if;
    insert into public.james_usage (install, day, event, count, version, os)
    values (
      p_install,
      p_day,
      item.key,
      least(floor((item.value)::text::numeric), 100000)::integer,
      left(coalesce(p_version, ''), 40),
      left(coalesce(p_os, ''), 20)
    )
    on conflict (install, day, event) do update
      set count = excluded.count,
          version = excluded.version,
          os = excluded.os,
          received_at = now();
    saved := saved + 1;
  end loop;
  return saved;
end;
$$;

-- „Gesendete Daten löschen“ in James: entfernt alles zu dieser Kennung.
create or replace function public.james_usage_forget(p_install uuid)
returns integer
language sql
security definer
set search_path = ''
as $$
  with gone as (
    delete from public.james_usage where install = p_install returning 1
  )
  select count(*)::integer from gone;
$$;

revoke all on function public.james_usage_report(uuid, date, text, text, jsonb) from public;
revoke all on function public.james_usage_forget(uuid) from public;
grant execute on function public.james_usage_report(uuid, date, text, text, jsonb) to anon, authenticated;
grant execute on function public.james_usage_forget(uuid) to anon, authenticated;

-- Übersicht für dich (nur im SQL-Editor bzw. mit dem Service-Schlüssel lesbar):
--   select * from public.james_usage_overview where day > current_date - 7 order by day desc, installs desc;
create or replace view public.james_usage_overview
with (security_invoker = true) as
select
  day,
  event,
  count(distinct install) as installs,
  sum(count) as total
from public.james_usage
group by day, event;

revoke all on public.james_usage_overview from anon, authenticated;

-- Alte Zähler nach 13 Monaten entfernen (bei Bedarf von Hand oder per pg_cron ausführen):
--   delete from public.james_usage where day < current_date - interval '13 months';
