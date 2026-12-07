-- James: Speicher für Konten (Gespräche, Gedächtnis, Notizen, Aufgaben, Fähigkeiten, Profil).
-- Einmal im SQL-Editor des eigenen Supabase-Projekts ausführen. Mehrfaches Ausführen schadet nicht.
--
-- Jede Zeile gehört genau einem Konto. Der Zeilenschutz (Row Level Security) sorgt dafür,
-- dass jedes Konto nur die eigenen Zeilen sieht und ändert.

create table if not exists public.james_records (
  user_id uuid not null default auth.uid() references auth.users (id) on delete cascade,
  kind text not null check (kind in ('conversation', 'memory', 'note', 'task', 'skill', 'settings')),
  id text not null check (char_length(id) between 1 and 80),
  -- Stand des Eintrags in Millisekunden seit 1970; der neuere Stand gewinnt.
  changed bigint not null check (changed > 0),
  deleted boolean not null default false,
  data jsonb not null default '{}'::jsonb,
  -- Vom Server gesetzt; Geräte holen alles, was sich seit ihrem letzten Abgleich geändert hat.
  updated_at timestamptz not null default clock_timestamp(),
  primary key (user_id, kind, id)
);

create index if not exists james_records_sync on public.james_records (user_id, updated_at, kind, id);

alter table public.james_records enable row level security;

revoke all on public.james_records from anon;
grant select, insert, update, delete on public.james_records to authenticated;

drop policy if exists "Eigene Zeilen lesen" on public.james_records;
create policy "Eigene Zeilen lesen" on public.james_records
  for select to authenticated using ((select auth.uid()) = user_id);

drop policy if exists "Eigene Zeilen anlegen" on public.james_records;
create policy "Eigene Zeilen anlegen" on public.james_records
  for insert to authenticated with check ((select auth.uid()) = user_id);

drop policy if exists "Eigene Zeilen ändern" on public.james_records;
create policy "Eigene Zeilen ändern" on public.james_records
  for update to authenticated
  using ((select auth.uid()) = user_id)
  with check ((select auth.uid()) = user_id);

drop policy if exists "Eigene Zeilen löschen" on public.james_records;
create policy "Eigene Zeilen löschen" on public.james_records
  for delete to authenticated using ((select auth.uid()) = user_id);

-- Ein älterer Stand überschreibt nie einen neueren; jede Änderung bekommt eine neue Serverzeit.
create or replace function public.james_records_touch()
returns trigger
language plpgsql
set search_path = ''
as $$
begin
  if tg_op = 'UPDATE' and new.changed < old.changed then
    return null;
  end if;
  new.updated_at := clock_timestamp();
  return new;
end;
$$;

drop trigger if exists james_records_touch on public.james_records;
create trigger james_records_touch
  before insert or update on public.james_records
  for each row execute function public.james_records_touch();

-- „Konto löschen“ in James: löscht den eigenen Benutzer und damit alle seine Zeilen.
create or replace function public.james_delete_account()
returns void
language sql
security definer
set search_path = ''
as $$
  delete from auth.users where id = (select auth.uid());
$$;

revoke all on function public.james_delete_account() from public, anon;
grant execute on function public.james_delete_account() to authenticated;
