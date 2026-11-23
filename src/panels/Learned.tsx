// Was James selbst gelernt hat (Fähigkeiten) und was er regelmäßig allein erledigt (Routinen).

import { useState } from "react";
import { Repeat, Sparkles, X } from "lucide-react";
import { getBackend } from "../backend";
import { useStore } from "../store";

export interface Skill { id: number; name: string; use_when: string; steps: string; uses: number; source: string; updated: string }
export interface Routine { id: number; prompt: string; at: string; days_text: string; next_run: number; last_run: number; last_result: string }

const report = (error: unknown) => useStore.setState({ error: error instanceof Error ? error.message : String(error) });

export function SkillsPanel({ data }: { data: any }) {
  const skills: Skill[] = Array.isArray(data?.skills) ? data.skills : [];
  const [removed, setRemoved] = useState<number[]>([]);
  const shown = skills.filter(s => !removed.includes(s.id));
  const remove = async (skill: Skill) => {
    try {
      await (await getBackend()).deleteSkill(skill.id);
      setRemoved(list => [...list, skill.id]);
    } catch (error) { report(error); }
  };
  if (shown.length === 0) return <p className="muted learned-empty"><Sparkles />Noch nichts gelernt. Nach Aufgaben mit mehreren Schritten merkt sich James, wie es ging.</p>;
  return <ul className="learned-list">
    {shown.map(skill => <li key={skill.id}>
      <span className="learned-icon" aria-hidden="true"><Sparkles /></span>
      <details>
        <summary><strong>{skill.name}</strong><small className="muted">{skill.use_when}</small></summary>
        <pre className="learned-steps">{skill.steps}</pre>
        <small className="muted">{skill.uses === 1 ? "1-mal genutzt" : `${skill.uses}-mal genutzt`} · {skill.source === "gelernt" ? "selbst gelernt" : "gespeichert"} · {skill.updated}</small>
      </details>
      <button type="button" className="icon-btn" title="Fähigkeit löschen" aria-label={`Fähigkeit „${skill.name}“ löschen`} onClick={() => void remove(skill)}><X /></button>
    </li>)}
  </ul>;
}

const when = (unix: number) => new Date(unix * 1000).toLocaleString("de-AT", { weekday: "short", day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit" });

export function RoutinesPanel({ data }: { data: any }) {
  const routines: Routine[] = Array.isArray(data?.routines) ? data.routines : [];
  const [removed, setRemoved] = useState<number[]>([]);
  const shown = routines.filter(r => !removed.includes(r.id));
  const remove = async (routine: Routine) => {
    try {
      await (await getBackend()).deleteRoutine(routine.id);
      setRemoved(list => [...list, routine.id]);
    } catch (error) { report(error); }
  };
  if (shown.length === 0) return <p className="muted learned-empty"><Repeat />Keine Routinen. Sag zum Beispiel: „Sag mir jeden Morgen um 7 das Wetter.“</p>;
  return <ul className="learned-list">
    {shown.map(routine => <li key={routine.id}>
      <span className="learned-icon" aria-hidden="true"><Repeat /></span>
      <div className="routine-body">
        <strong>{routine.prompt}</strong>
        <small className="muted">{routine.days_text} um {routine.at} · nächstes Mal {when(routine.next_run)}</small>
        {routine.last_result && <details><summary>Letztes Ergebnis{routine.last_run ? ` (${when(routine.last_run)})` : ""}</summary><p className="routine-result">{routine.last_result}</p></details>}
      </div>
      <button type="button" className="icon-btn" title="Routine löschen" aria-label={`Routine „${routine.prompt}“ löschen`} onClick={() => void remove(routine)}><X /></button>
    </li>)}
  </ul>;
}
