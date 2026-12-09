// Lernbereich: ein Ort für alles Lernen. Thema erklären lassen, Quiz, Lernkarten aus Dateien, fällige Karten und Schwächen.

import { useState } from "react";
import { FileUp, Flame, GraduationCap, Layers, Lightbulb, ListChecks, Target } from "lucide-react";
import { useStore } from "../store";
import { explainPrompt, streakText, weakText, type StudyStats } from "../learnLogic";
import { track } from "../telemetry";
import { openFlashcards } from "./learnActions";

/** Nachricht an James für ein Quiz zu einem Thema. */
const quizPrompt = (topic: string) => `Mach mir ein Quiz mit 5 Fragen zu: ${topic.replace(/\s+/g, " ").trim().slice(0, 200)}`;

export function LearnHub({ initial }: { initial: unknown }) {
  const data = (initial ?? {}) as { stats?: StudyStats | null; note?: string };
  const stats = data.stats ?? null;
  const [topic, setTopic] = useState("");
  const busy = useStore(s => !s.ready || s.submitting || s.state === "thinking" || s.confirms.length > 0);
  const send = (text: string, event: string) => {
    track(event);
    void useStore.getState().send(text).catch(() => {});
    setTopic("");
  };
  const ready = topic.trim().length >= 2 && !busy;
  return <div className="learn-hub">
    <section className="learn-block">
      <h3><Lightbulb aria-hidden="true" />Thema verstehen</h3>
      <p className="muted">James erklärt Schritt für Schritt und prüft danach mit Fragen. Was du falsch beantwortest, übt James später mit dir.</p>
      <form className="learn-topic" onSubmit={event => { event.preventDefault(); if (ready) send(explainPrompt(topic), "learn:explain_start"); }}>
        <input value={topic} onChange={event => setTopic(event.target.value)} maxLength={200} placeholder="z. B. Bruchrechnen, Photosynthese, Past Tense" aria-label="Thema" />
        <button type="submit" className="primary" disabled={!ready}>Erklären</button>
        <button type="button" disabled={!ready} onClick={() => send(quizPrompt(topic), "learn:quiz_start")}><ListChecks aria-hidden="true" />Quiz</button>
      </form>
    </section>
    <section className="learn-block">
      <h3><FileUp aria-hidden="true" />Lernkarten aus Dateien</h3>
      <p className="muted">PDF, Word, Folien oder Notizen wählen: James macht daraus Lernkarten. Du siehst sie vor dem Speichern.</p>
      <button type="button" disabled={busy} onClick={() => { track("learn:file_cards_start"); window.dispatchEvent(new Event("james:learn-files")); }}>
        <FileUp aria-hidden="true" />Dateien wählen</button>
    </section>
    <section className="learn-block">
      <h3><GraduationCap aria-hidden="true" />Üben</h3>
      {stats ? <>
        <div className="learn-stats">
          <span className={stats.streak > 0 ? "learn-chip hot" : "learn-chip"}><Flame />{streakText(stats.streak)}</span>
          <span className="learn-chip"><Layers />{stats.total} Karten</span>
        </div>
        <div className="learn-practice">
          <button type="button" className={stats.due > 0 ? "primary" : ""} disabled={stats.total === 0} onClick={() => void openFlashcards("")}>
            <Layers aria-hidden="true" />{stats.due > 0 ? `${stats.due} fällige Karten` : "Lernkarten ansehen"}</button>
          <button type="button" disabled={(stats.weak ?? 0) === 0} onClick={() => void openFlashcards("", true)} title="Karten und Fragen, die du zuletzt falsch hattest">
            <Target aria-hidden="true" />{(stats.weak ?? 0) > 0 ? `${weakText(stats.weak)} üben` : "Keine Schwächen"}</button>
        </div>
      </> : <p className="muted">{data.note || "Lernkarten sind gerade nicht verfügbar."}</p>}
    </section>
  </div>;
}
