import test from "node:test";
import assert from "node:assert/strict";
import { ANSWER_MS, CaptureEpoch, FOLLOW_UP_MS, SpeechActivity, followUpMs, interpretWake, mightBeWake, pauseAfter, setWakeName } from "../src/voiceLogic.ts";
import { speechPassages } from "../src/speech.ts";

test("stale captures remain invalid after a restart", () => {
  const epoch = new CaptureEpoch();
  const first = epoch.start();
  assert.equal(epoch.isCurrent(first), true);
  epoch.cancel();
  const second = epoch.start();
  assert.equal(epoch.isCurrent(first), false);
  assert.equal(epoch.isCurrent(second), true);
  epoch.cancel();
  assert.equal(epoch.isCurrent(second), false);
});

test("wake word accepts same-utterance or timely follow-up commands", () => {
  assert.deepEqual(interpretWake("Hey James, wie spät?", 0, 100), { command: "wie spät?", armedUntil: 0 });
  const armed = interpretWake("James", 0, 100);
  assert.deepEqual(armed, { command: "", armedUntil: 12_100 });
  assert.deepEqual(interpretWake("Wetter in Wien", armed.armedUntil, 200), { command: "Wetter in Wien", armedUntil: 0 });
});

test("unrelated and late speech does not trigger a command", () => {
  assert.deepEqual(interpretWake("Wetter in Wien", 0, 100), { command: "", armedUntil: 0 });
  assert.deepEqual(interpretWake("Wetter in Wien", 12_100, 12_100), { command: "", armedUntil: 0 });
  assert.deepEqual(interpretWake("", 12_100, 200), { command: "", armedUntil: 12_100 });
  assert.deepEqual(interpretWake("jarvisartig", 0, 100), { command: "", armedUntil: 0 });
});

test("a missing meter is distinct from silence or a single impulse", () => {
  const capture = new SpeechActivity();
  assert.equal(capture.detected, null);
  [0, 0.002, 0.2, 0.001, 0.002].forEach((rms, i) => capture.observe(rms, i * 90));
  assert.equal(capture.detected, false);
  assert.equal(capture.finished(8000, 800), false);
});

test("manual capture rejects measured silence and keeps faint or unmetered recordings", () => {
  const capture = new SpeechActivity();
  assert.equal(capture.measuredSilence(1000), false);
  capture.observe(0, 100);
  capture.observe(0.00002, 200);
  assert.equal(capture.measuredSilence(220), false);
  capture.observe(0, 300);
  assert.equal(capture.measuredSilence(380), true);
  assert.equal(capture.measuredSilence(1000), false);
  capture.observe(0, 1000);
  assert.equal(capture.measuredSilence(1050), false);

  const quietVoice = new SpeechActivity();
  [0.00002, 0.001, 0.003, 0.00001].forEach((rms, i) => quietVoice.observe(rms, i * 95));
  assert.equal(quietVoice.detected, false);
  assert.equal(quietVoice.measuredSilence(360), false);
});

test("quiet speech and a resumed phrase honor the chosen pause length", () => {
  const capture = new SpeechActivity();
  for (let i = 0; i <= 5; i++) capture.observe(0.002, i * 90);
  capture.observe(0.014, 600);
  capture.observe(0.013, 690);
  assert.equal(capture.detected, true);
  capture.observe(0.002, 1490);
  assert.equal(capture.finished(1490, 800), true);
  assert.equal(capture.finished(1490, 2000), false);
  capture.observe(0.011, 1800);
  assert.equal(capture.finished(3799, 2000), false);
  assert.equal(capture.finished(3800, 2000), true);
});

test("steady background noise after speech still ends the recording at the pause", () => {
  const capture = new SpeechActivity();
  let t = 0;
  for (let i = 0; i < 6; i++) capture.observe(0.002, t += 90);
  // Spoken command, then a laptop fan or automatic gain lifts the floor above the old release threshold.
  for (let i = 0; i < 15; i++) capture.observe(0.06, t += 90);
  assert.equal(capture.detected, true);
  const lastWord = t;
  for (let i = 0; i < 20; i++) capture.observe(0.012, t += 90);
  assert.equal(capture.finished(lastWord + 1300, 1300), true);
  // A quiet word in the same noise keeps the phrase open.
  const speaking = new SpeechActivity();
  t = 0;
  for (let i = 0; i < 6; i++) speaking.observe(0.002, t += 90);
  for (let i = 0; i < 10; i++) speaking.observe(0.05, t += 90);
  for (let i = 0; i < 5; i++) speaking.observe(0.03, t += 90);
  assert.equal(speaking.finished(t + 100, 1300), false);
});

test("narration groups short German sentences and removes code before splitting", () => {
  assert.deepEqual(speechPassages("Guten Morgen. Alles klar?\n```rust\nfn main() {}\n```\nBis bald!"), ["Guten Morgen. Alles klar? Bis bald!"]);
  assert.deepEqual(speechPassages("Heute z. B. Regen.\nMorgen Sonne."), ["Heute zum Beispiel Regen. Morgen Sonne."]);
  assert.deepEqual(speechPassages("Vorher.\n~~~js\n" + "nicht vorlesen ".repeat(80)), ["Vorher."]);
  assert.deepEqual(speechPassages("[Quelle](https://example.com/" + "x".repeat(900) + ")."), ["Quelle."]);
  assert.deepEqual(speechPassages("- Milch\n- Brot"), ["Milch. Brot"]);
  assert.deepEqual(speechPassages("| Titel | Betrag |\n| --- | ---: |\n| Auftrag | 19,05 € |"), ["Titel, Betrag. Auftrag, 19 Euro und 5 Cent"]);
});

test("long speech passages preserve words and Unicode characters", () => {
  const text = "Aufträge ".repeat(105) + "fertig.";
  const passages = speechPassages(text);
  assert.ok(passages.length > 1);
  assert.ok(passages.every(chunk => chunk.length <= 280));
  assert.equal(passages.join(" "), text);
  const long = "ö𝄞".repeat(360);
  const chunks = speechPassages(long);
  assert.equal(chunks.join(""), long);
  assert.ok(chunks.every(chunk => chunk.length <= 280 && chunk.isWellFormed()));
});

test("orb and status follow the turn first, then microphone, then voice", async () => {
  const { displayState } = await import("../src/voiceLogic.ts");
  assert.equal(displayState("idle", "idle", false), "idle");
  assert.equal(displayState("idle", "opening", false), "listening");
  assert.equal(displayState("idle", "recording", true), "hearing");
  assert.equal(displayState("idle", "transcribing", false), "transcribing");
  assert.equal(displayState("idle", "idle", true), "speaking");
  assert.equal(displayState("thinking", "recording", true), "thinking");
});

test("double clap needs two separated short impulses", async () => {
  const { DoubleClap } = await import("../src/voiceLogic.ts");
  const detect = samples => {
    const detector = new DoubleClap();
    return samples.some(([time, amplitude]) => detector.sample(amplitude, time));
  };
  assert.ok(detect([[0,.4],[32,.01],[300,.5],[335,.02]]));
  assert.equal(detect([[0,.4],[32,.01]]),false);
  assert.equal(detect([[0,.4],[250,.01],[450,.5],[480,.02]]),false);
  assert.equal(detect([[0,.4],[32,.01],[1200,.5],[1232,.02]]),false);
});

test("wake word tolerates greetings and typical Whisper spellings", () => {
  assert.equal(interpretWake("Okay James, wie wird das Wetter?", 0, 1).command, "wie wird das Wetter?");
  assert.equal(interpretWake("Hallo James.", 0, 1).armedUntil, 12_001);
  assert.equal(interpretWake("Hey Games, stell einen Timer.", 0, 1).command, "stell einen Timer.");
  assert.equal(interpretWake("„Hey, Chames.“", 0, 1).armedUntil, 12_001);
  assert.equal(interpretWake("Hey Dschäims mach Musik leiser", 0, 1).command, "mach Musik leiser");
  // Ohne Anrede sind „Games“ und „Jamie“ gewöhnliche Wörter.
  assert.deepEqual(interpretWake("Ich spiele heute Games", 0, 1), { command: "", armedUntil: 0 });
  assert.deepEqual(interpretWake("Jamie kommt morgen", 0, 1), { command: "", armedUntil: 0 });
});

test("wake follow-up survives transcription latency", () => {
  assert.equal(interpretWake("Wie spät ist es?", 12000, 20000, 10000).command, "Wie spät ist es?");
  assert.equal(interpretWake("Hey, James, lies vor.", 0, 1).command, "lies vor.");
  assert.equal(interpretWake("Hey Jame, wie geht's dir?", 0, 1).command, "wie geht's dir?");
  assert.equal(interpretWake("Hey Jens, mach das Licht an.", 0, 1).command, "mach das Licht an.");
  assert.deepEqual(interpretWake("Jens kommt morgen", 0, 1), { command: "", armedUntil: 0 });
  // So schreibt Whisper Small den Satz: mit Satzzeichen nach Gruß und Name.
  assert.equal(interpretWake("Hey, James! Mach das Licht im Wohnzimmer an!", 0, 1).command, "Mach das Licht im Wohnzimmer an!");
  assert.equal(interpretWake("Wie geht's dir, James?", 0, 1).command, "Wie geht's dir?");
  assert.equal(interpretWake("Mach das Licht an James", 0, 1).command, "Mach das Licht an");
});

test("dates sound like dates in German speech", async () => {
  const { spokenForm } = await import("../src/speech.ts");
  assert.equal(spokenForm("Do. 19.11.2026 um 10:05 Uhr"), "Donnerstag 19. November 2026 um 10 Uhr 5");
});

test("local speech recognition needs no OpenAI key and drops Whisper silence phrases", async () => {
  const { canListen, cleanTranscript } = await import("../src/localStt.ts");
  const { setupProblems } = await import("../src/setupLogic.ts");
  assert.equal(canListen({ mic_enabled: true, transcription_model: "local" }, {}), true);
  assert.equal(canListen({ mic_enabled: true, transcription_model: "gpt-transcribe" }, {}), false);
  assert.equal(canListen({ mic_enabled: true, transcription_model: "gpt-transcribe" }, { openai: true }), true);
  assert.equal(canListen({ mic_enabled: false, transcription_model: "local" }, {}), false);
  const draft = { provider: "mock", mic_enabled: true };
  assert.deepEqual(setupProblems({ ...draft, transcription_model: "local" }, {}, {}), []);
  assert.equal(setupProblems({ ...draft, transcription_model: "whisper-1" }, {}, {}).length, 1);
  assert.equal(cleanTranscript(" Untertitel im Auftrag des ZDF, 2021 "), "");
  assert.equal(cleanTranscript("Vielen Dank fürs Zuschauen!"), "");
  assert.equal(cleanTranscript("Untertitel der Amara.org-Community."), "");
  assert.equal(cleanTranscript("Erklär mir den Ausdruck Danke fürs Zuhören."), "Erklär mir den Ausdruck Danke fürs Zuhören.");
  assert.equal(cleanTranscript("Untertitel von Englisch auf Deutsch übersetzen."), "Untertitel von Englisch auf Deutsch übersetzen.");
  assert.equal(cleanTranscript(" ... "), "");
  assert.equal(cleanTranscript("  Wie wird das Wetter   morgen? "), "Wie wird das Wetter morgen?");
  assert.equal(cleanTranscript("Was läuft heute im ZDF?"), "Was läuft heute im ZDF?");
});

test("voice models are released only after a quiet pause and use the GPU only in normal memory mode", async (t) => {
  const { releaseWhenIdle, setVoiceGpu, hasGpu } = await import("../src/localStt.ts");
  t.mock.timers.enable({ apis: ["setTimeout"] });
  let released = 0;
  const idle = releaseWhenIdle(1000, () => { released++; });
  idle();
  t.mock.timers.tick(900);
  idle(); // Erneute Nutzung schiebt die Freigabe hinaus.
  t.mock.timers.tick(900);
  assert.equal(released, 0);
  t.mock.timers.tick(100);
  assert.equal(released, 1);
  t.mock.timers.tick(5000);
  assert.equal(released, 1);
  setVoiceGpu(false);
  assert.equal(await hasGpu(), false);
});

test("Kokoro voices get clean phonemes in short chunks and James is the default", async () => {
  const { kokoroPhonemes, phonemeChunks } = await import("../src/kokoroText.ts");
  const { localVoice, voiceChoice } = await import("../src/voiceChoice.ts");
  const vocab = Object.fromEntries([..."ʦʧɡyɐəlnmɔʊuaːˈ .,!?dɛɾk"].map((ch, i) => [ch, i + 1]));
  assert.equal(kokoroPhonemes("tsˈuːk!dɛɾ ɡʏ", vocab), "ʦˈuːk! dɛɾ ɡy");
  assert.equal(kokoroPhonemes("ɡˈuːtən", { ...vocab, t: 99, u: 98 }), "ɡˈuːtən");
  assert.equal(kokoroPhonemes("ʀaʊ", vocab), "aʊ");
  assert.equal(kokoroPhonemes("bˈ??k ja?nein", { ...vocab, b: 50, j: 51, e: 52, i: 53 }), "bˈʊɐk ja? nein");
  const chunks = phonemeChunks("aaaa, bbbb. cccc! dddd", 12);
  assert.deepEqual(chunks, ["aaaa, bbbb.", "cccc! dddd"]);
  const longClause = "eins zwei drei vier fünf sechs sieben acht";
  const wordChunks = phonemeChunks(longClause, 13);
  assert.equal(wordChunks.join(" "), longClause);
  assert.ok(wordChunks.every(c => c.length <= 13));
  assert.ok(phonemeChunks("x".repeat(30), 12).every(c => c.length <= 12));
  assert.equal(localVoice({}), "james");
  assert.equal(localVoice({ tts_engine: "auto", voice_gender: "female" }), "james");
  assert.equal(localVoice({ tts_engine: "martin" }), "martin");
  assert.equal(localVoice({ tts_engine: "canora" }), "jonas");
  assert.equal(localVoice({ tts_engine: "canora", voice_gender: "female" }), "lena");
  assert.equal(voiceChoice({ tts_engine: "piper_hd" }), "piper_hd");
  assert.equal(voiceChoice({}), "james");
  assert.equal(voiceChoice({ tts_engine: "martin" }), "martin");
  assert.equal(voiceChoice({ tts_engine: "qwen", voice_gender: "female" }), "qwen_female");
  assert.equal(localVoice({ tts_engine: "qwen" }), null);
});

test("Google voice is selectable next to OpenAI and matches the backend's voice list", async () => {
  const { GOOGLE_VOICES, VOICE_CHOICES, localVoice, voiceChoice } = await import("../src/voiceChoice.ts");
  const { readFileSync } = await import("node:fs");
  assert.equal(voiceChoice({ tts_engine: "google" }), "google_female");
  assert.equal(voiceChoice({ tts_engine: "google", voice_gender: "male" }), "google_male");
  assert.equal(voiceChoice({ tts_engine: "openai" }), "openai");
  assert.equal(localVoice({ tts_engine: "google" }), null);
  const ids = VOICE_CHOICES.map(v => v.id);
  assert.ok(ids.includes("openai") && ids.includes("google_female") && ids.includes("google_male"));
  const rust = readFileSync(new URL("../src-tauri/src/google_tts.rs", import.meta.url), "utf8");
  const list = rust.match(/pub const VOICES: &\[&str\] = &\[([^\]]*)\]/)[1];
  assert.deepEqual([...list.matchAll(/"(\w+)"/g)].map(m => m[1]), [...GOOGLE_VOICES]);
});

test("polished voice audio keeps soft endings, even loudness and punctuation pauses", async () => {
  const { pauseAfter, polishedWav } = await import("../src/kokoroText.ts");
  assert.equal(pauseAfter("hallo."), 0.32);
  assert.equal(pauseAfter("wirklich?"), 0.36);
  assert.equal(pauseAfter("wirklich?”"), 0.36);
  assert.equal(pauseAfter("erstens,"), 0.14);
  assert.equal(pauseAfter("ohne"), 0.08);
  const rate = 1000;
  // Quiet speech (amplitude 0.02) with a soft tail (0.005) and silent edges.
  const part = () => Float32Array.from({ length: 400 }, (_, i) => i < 50 || i >= 350 ? 0 : i >= 300 ? 0.005 * Math.sin(i) : 0.02 * Math.sin(i));
  const wav = new DataView(await polishedWav([part(), part()], rate, [0.32, 0.32]).arrayBuffer());
  const samples = (wav.byteLength - 44) / 2;
  const values = Array.from({ length: samples }, (_, i) => wav.getInt16(44 + i * 2, true) / 0x8000);
  const loud = values.filter(v => Math.abs(v) > 0.004);
  const rms = Math.sqrt(loud.reduce((s, v) => s + v * v, 0) / loud.length);
  assert.ok(rms > 0.05 && rms < 0.12, `rms ${rms}`);
  assert.ok(values.every(v => Math.abs(v) <= 1));
  // Between the parts sits the sentence pause (320 samples at 1 kHz), and a short tail at the end.
  let longest = 0, run = 0;
  for (const v of values) { run = v === 0 ? run + 1 : 0; longest = Math.max(longest, run); }
  assert.ok(longest >= 310 && longest <= 330, `pause ${longest}`);
  // The soft tail survives trimming: more than the 250 loud samples per part are kept.
  assert.ok(samples > 2 * 250 + 320 + 120);
  assert.throws(() => polishedWav([new Float32Array(400)], rate), /Stille/);
});

test("German voice keeps punctuation and reads short units and titles naturally", async () => {
  const { spokenForm, AnswerNarration } = await import("../src/speech.ts");
  assert.equal(spokenForm("Prof. Klein wartet 1 Min. und nimmt 500 g. Es kostet €3,50."),
    "Professor Klein wartet eine Minute und nimmt 500 Gramm. Es kostet 3 Euro und 50 Cent.");
  // The full stop after a closing abbreviation still ends the sentence.
  assert.equal(spokenForm("Das dauert 1 Std."), "Das dauert eine Stunde.");
  assert.equal(spokenForm("Fertig in 1 Min. oder nach 15 Min. Pause"), "Fertig in einer Minute oder nach 15 Minuten Pause");
  // Units stand alone only: German letters and file names stay untouched.
  assert.equal(spokenForm("Nimm 2 löffel Zucker und 1,5 l Wasser"), "Nimm 2 löffel Zucker und 1,5 Liter Wasser");
  assert.equal(spokenForm("Öffne 3g.txt, dann 250 ml."), "Öffne 3g.txt, dann 250 Milliliter.");
  const narration = new AnswerNarration();
  assert.equal(narration.grow("Bitte denk heute Nachmittag an Folgendes: "), "");
  const answer = "Bitte denk heute Nachmittag an Folgendes: „Ruf mich an!“ Danach";
  assert.equal(narration.grow(answer), "Bitte denk heute Nachmittag an Folgendes: „Ruf mich an!“");
  assert.equal(narration.finish(answer + " gehen wir los."), " Danach gehen wir los.");
});

test("speech envelope follows loudness and stays silent for silence", async () => {
  const { envelope, levelAt, ENVELOPE_STEP } = await import("../src/speechEnvelope.ts");
  const rate = 1000;
  const window = Math.round(rate * ENVELOPE_STEP);
  const samples = new Float32Array(window * 3);
  for (let i = window; i < window * 2; i++) samples[i] = i % 2 ? 0.5 : -0.5;
  for (let i = window * 2; i < window * 3; i++) samples[i] = i % 2 ? 0.25 : -0.25;
  const values = envelope(samples, rate);
  assert.equal(values.length, 3);
  assert.equal(values[0], 0);
  assert.equal(values[1], 1);
  assert.ok(Math.abs(values[2] - 0.5) < 1e-6);
  assert.ok(Math.abs(levelAt(values, ENVELOPE_STEP * 1.5) - 0.75) < 1e-6);
  assert.equal(levelAt(values, 10), 0);
  assert.equal(levelAt(values, Number.NaN), 0);
  assert.deepEqual([...envelope(new Float32Array(100), rate)], [0, 0, 0]);
});

test("spokenForm liest nur echte Uhrzeiten als Uhr", async () => {
  const { spokenForm } = await import("../src/speech.ts");
  assert.equal(spokenForm("Bayern gewinnt 2:1"), "Bayern gewinnt 2:1");
  assert.equal(spokenForm("Treffen um 9:30"), "Treffen um 9 Uhr 30");
  assert.equal(spokenForm("ab 8:00 geöffnet"), "ab 8 Uhr geöffnet");
  assert.equal(spokenForm("Start 14:15 Uhr"), "Start 14 Uhr 15");
});

test("short spoken answers approve or deny a pending approval, a no wins", async () => {
  const { confirmAnswer } = await import("../src/voiceLogic.ts");
  for (const yes of ["Ja", "ja bitte!", "Okay.", "Mach das", "Einverstanden", "Hey James, ja", "in Ordnung", "Ja, mach's"]) assert.equal(confirmAnswer(yes), true, yes);
  for (const no of ["Nein", "nee danke", "Lass es", "Abbrechen", "Ja, aber nicht jetzt", "Auf keinen Fall", "Nö"]) assert.equal(confirmAnswer(no), false, no);
  // Long sentences or unrelated speech do not count as an answer.
  assert.equal(confirmAnswer("Ja also ich habe heute viel zu tun im Büro"), null);
  assert.equal(confirmAnswer("Wie wird das Wetter?"), null);
  assert.equal(confirmAnswer(""), null);
  // The spoken question itself is no answer: James' echo must not approve.
  assert.equal(confirmAnswer("Link im Browser öffnen. Darf ich?"), null);
});

test("short app commands are handled locally, everything else goes to James", async () => {
  const { appCommand } = await import("../src/voiceLogic.ts");
  assert.equal(appCommand("Stopp!"), "stop");
  assert.equal(appCommand("Sei still."), "stop");
  assert.equal(appCommand("Neues Gespräch bitte"), "new_chat");
  assert.equal(appCommand("Öffne die Einstellungen"), "settings");
  assert.equal(appCommand("Zeig den Verlauf"), "history");
  assert.equal(appCommand("Money Engine"), "money");
  assert.equal(appCommand("Öffne die Modelle"), "models");
  assert.equal(appCommand("Zeig das Gedächtnis"), "memory");
  assert.equal(appCommand("Mein Konto"), "account");
  assert.equal(appCommand("Welches Modell bist du?"), null);
  assert.equal(appCommand("Schließen"), "close");
  assert.equal(appCommand("Sprich schneller"), "faster");
  assert.equal(appCommand("langsamer bitte"), "slower");
  assert.equal(appCommand("Vorlesen aus"), "speak_off");
  assert.equal(appCommand("Was hast du gesagt?"), "repeat");
  assert.equal(appCommand("Hör nicht mehr zu"), "listen_off");
  // Requests with more content stay with James and his tools.
  assert.equal(appCommand("Stopp die Musik"), null);
  assert.equal(appCommand("Schließ das Fenster von Word"), null);
  assert.equal(appCommand("Wie wird das Wetter morgen?"), null);
});

test("speech span measures only the spoken part of a recording", () => {
  const speech = new SpeechActivity();
  let t = 0;
  for (let i = 0; i < 5; i++) speech.observe(0.001, t += 100);
  assert.equal(speech.spokenMs, 0);
  for (let i = 0; i < 10; i++) speech.observe(0.05, t += 100);
  for (let i = 0; i < 5; i++) speech.observe(0.001, t += 100);
  assert.ok(speech.spokenMs >= 800 && speech.spokenMs <= 1000, String(speech.spokenMs));
});

test("quick recognition hands likely wake words to the exact model", () => {
  for (const heard of ["Hey James, wie spät ist es?", "Hey Jens", "Hallo.", "Dschejms", "Chames, mach Musik"]) assert.ok(mightBeWake(heard), heard);
  for (const noise of ["Untertitel im Auftrag des ZDF.", "Vielen Dank.", "Und dann haben wir das gemacht."]) assert.ok(!mightBeWake(noise), noise);
});

test("steady background noise raises the threshold of the next recording", () => {
  // Ein Lüfter rauscht gleichmäßig mit 0.012: In der ersten Aufnahme zählt er noch als Sprache.
  const first = new SpeechActivity();
  for (let t = 0; t <= 2000; t += 80) first.observe(0.012, t);
  assert.equal(first.detected, true);
  // Die nächste Aufnahme kennt das Rauschen und hört nur noch lautere Stimmen.
  const next = new SpeechActivity(first.noiseFloor);
  for (let t = 0; t <= 2000; t += 80) next.observe(0.012, t);
  assert.equal(next.detected, false);
  for (let t = 2080; t <= 2600; t += 80) next.observe(0.06, t);
  assert.equal(next.detected, true);
  // Sehr lautes Rauschen hebt die Schwelle nur begrenzt: Lautes Sprechen kommt immer durch.
  assert.ok(new SpeechActivity(1).noiseFloor <= 0.03);
});

test("alarms are recognised by their mark and lose it for display", async () => {
  const { splitAlarm, ALARM_MARK } = await import("../src/alarmLogic.ts");
  assert.deepEqual(splitAlarm(`${ALARM_MARK}Aufstehen`), { alarm: true, text: "Aufstehen" });
  assert.deepEqual(splitAlarm("Wäsche aufhängen"), { alarm: false, text: "Wäsche aufhängen" });
});

test("automatische Auswahl ignoriert leere Stimmenkennungen", async () => {
  const { pickVoice } = await import("../src/speech.ts");
  const voices = [
    { voiceURI: "", name: "Aria Online", lang: "en-US" },
    { voiceURI: "de", name: "Conrad Natural", lang: "de-DE" },
  ];
  assert.equal(pickVoice(voices, "", "male"), voices[1]);
});

test("Vorlesen von Wetter, Maßen und Leistung", () => {
  assert.deepEqual(speechPassages("−3,5 °C, -4°F, 5 m/s und 2 mm Regen."),
    ["minus 3,5 Grad Celsius, minus 4 Grad Fahrenheit, 5 Meter pro Sekunde und 2 Millimeter Regen."]);
  assert.deepEqual(speechPassages("2 m, 30 m², 90m³ und 5 kW."), ["2 Meter, 30 Quadratmeter, 90 Kubikmeter und 5 Kilowatt."]);
  assert.deepEqual(speechPassages("3m.txt, 5 ms, 4 ml, 9 m/s² und 2 kWh."), ["3m.txt, 5 ms, 4 Milliliter, 9 m/s² und 2 kWh."]);
});

test("Kerstin liest „ich“ mit ihrer eigenen Lauttabelle und behält Satzgrenzen", async () => {
  const { piperIds, espeakText } = await import("../src/piperText.ts");
  const config = { num_symbols: 130, phoneme_id_map: {
    "^": [1], "_": [0], "$": [2], "ɪ": [74], "ç": [40], ".": [10], "d": [17], "?": [13],
    "b": [15], "ʊ": [100], "ɐ": [50], "k": [23],
  } };
  const row = { ipa: "ɪc\u0327.dɪc\u0327?", ids: [1, 0, 74, 0, 16, 0, 140, 0, 10, 0, 2, 1, 0, 17, 0, 74, 0, 16, 0, 140, 0, 13, 0, 2] };
  assert.deepEqual(piperIds(row, config), [1, 0, 74, 0, 40, 0, 10, 0, 2, 1, 0, 17, 0, 74, 0, 40, 0, 13, 0, 2]);
  assert.equal(piperIds(row, { ...config, num_symbols: 256 }), row.ids);
  assert.deepEqual(piperIds({ ipa: "b??k", ids: [1, 0, 15, 0, 13, 0, 13, 0, 23, 0, 2] }, config), [1, 0, 15, 0, 100, 0, 50, 0, 23, 0, 2]);
  assert.equal(espeakText("Hallo, ich bin James. Jameson bleibt."), "Hallo, ich bin Dschejms. Jameson bleibt.");
});

test("bei überlappender Sprachausgabe sind nur Abbruchbefehle erlaubt", async () => {
  const { safeDuringPlayback } = await import("../src/voiceLogic.ts");
  for (const phrase of ["Stopp!", "Hey James, hör auf!", "Mikrofon aus"]) assert.equal(safeDuringPlayback(phrase), true, phrase);
  for (const phrase of ["Ja", "Nein", "Hey James, neues Gespräch", "Einstellungen", "Erklär mir das"]) {
    assert.equal(safeDuringPlayback(phrase), false, phrase);
  }
});

test("a finished question shortens the pause, everything else keeps it", () => {
  assert.equal(pauseAfter("Hey James, wie spät ist es?", 1300), 800);
  assert.equal(pauseAfter("„Wie spät ist es?“", 1300), 800);
  assert.equal(pauseAfter("Wie spät ist es?", 800), 800);
  assert.equal(pauseAfter("Wie spät ist es?", 2000), 2000);
  assert.equal(pauseAfter("Hey James?", 1300), 1300);
  assert.equal(pauseAfter("Stell einen Wecker auf sieben Uhr.", 1300), 1300);
});

test("speaking on after a pause moves the last spoken moment, noise does not", () => {
  const speech = new SpeechActivity();
  assert.equal(speech.lastSpeechAt, null);
  assert.equal(speech.maybeStarting, false);
  let now = 0;
  speech.observe(0.1, now);
  assert.equal(speech.maybeStarting, true);
  now += 80;
  for (; now < 1000; now += 80) speech.observe(0.1, now);
  const first = speech.lastSpeechAt;
  for (; now < 1600; now += 80) speech.observe(0.002, now);
  assert.equal(speech.maybeStarting, false);
  assert.equal(speech.lastSpeechAt, first);
  assert.ok(speech.finished(now, 400));
  speech.observe(0.1, now);
  assert.notEqual(speech.lastSpeechAt, first);
});

test("the chosen name wakes, the others do not", () => {
  try {
    for (const [name, call] of [["ultron", "Hey Ulton"], ["friday", "Hey Friday"], ["weekend", "Hey Weekend"]]) {
      setWakeName(name);
      assert.equal(interpretWake(call + ", wie spät ist es?", 0, 1000).command, "wie spät ist es?", name);
      assert.equal(interpretWake("Hey James, wie spät ist es?", 0, 1000).command, "", name);
    }
    setWakeName("friday");
    assert.equal(interpretWake("Am Friday habe ich frei.", 0, 1000).command, "");
  } finally { setWakeName("james"); }
  assert.equal(interpretWake("Heyjames, hallo", 0, 1000).command, "hallo");
});

test("talk before „Hey James“ is ignored, a name at the end still works", () => {
  const waiting = { command: "", armedUntil: 13_000 };
  assert.deepEqual(interpretWake("Ich gehe dann mal einkaufen. Hey James.", 0, 1000), waiting);
  assert.deepEqual(interpretWake("und dann sagte er nein, hey James", 0, 1000), waiting);
  assert.equal(interpretWake("Ich gehe jetzt. Hey James, wie ist das Wetter?", 0, 1000).command, "wie ist das Wetter?");
  assert.equal(interpretWake("Wie ist das Wetter James", 0, 1000).command, "Wie ist das Wetter");
  assert.equal(interpretWake("Das war lustig. Wie ist das Wetter, James?", 0, 1000).command, "Wie ist das Wetter?");
  assert.equal(interpretWake("Wie ist das Wetter, hey James?", 0, 1000).command, "Wie ist das Wetter?");
});

test("after an answer the conversation stays open, longer after a question, closed after a goodbye", () => {
  assert.equal(followUpMs("Wie wird das Wetter?", "Morgen wird es sonnig."), FOLLOW_UP_MS);
  assert.equal(followUpMs("Mein Tag war mies.", "Oh nein. Was war denn los?"), ANSWER_MS);
  for (const said of ["Danke, das war's.", "Tschüss James!", "Nein, das war alles, danke.", "Gute Nacht", "Danke", "Okay, danke dir!", "Danke James.", "Ich bin fertig."]) assert.equal(followUpMs(said, "Bis bald. Noch etwas?"), 0, said);
  for (const said of ["Was heißt Gute Nacht auf Italienisch?", "Das war's wert, oder?", "Danke, und wie wird es morgen?", "Bist du fertig?"]) assert.notEqual(followUpMs(said, "Ja."), 0, said);
});

test("quiet sound in the background does not keep the recording open", () => {
  // Fernseher oder Gespräch nebenan: ein Viertel so laut wie der Sprecher.
  const speech = new SpeechActivity();
  let time = 0;
  for (let i = 0; i < 20; i++) speech.observe(0.1, time += 80);
  const spoken = speech.lastSpeechAt;
  for (let i = 0; i < 18; i++) speech.observe(0.025, time += 80);
  assert.equal(speech.lastSpeechAt, spoken);
  assert.ok(speech.finished(time, 1300));
  assert.equal(speech.firstSpeechAt, 160);
});

test("while only waiting for the name the status does not claim to listen", async () => {
  const { displayState } = await import("../src/voiceLogic.ts");
  assert.equal(displayState("idle", "recording", false, true), "waiting");
  assert.equal(displayState("idle", "recording", true, true), "speaking");
  assert.equal(displayState("thinking", "recording", false, true), "thinking");
  // Nach Ablauf der Zeit begonnen: kein Auftrag mehr, auch wenn die Aufnahme schon vorher lief.
  assert.equal(interpretWake("Gib mir mal das Salz", 10_000, 14_000, 11_000).command, "");
  assert.equal(interpretWake("Und morgen?", 10_000, 14_000, 9_500).command, "Und morgen?");
});

test("the voice uses finer synthesis only with enough audio ahead", async () => {
  const { breath, canBeFine } = await import("../src/jamesModel.ts");
  const text = "Morgen wird es in Wien sonnig, bei bis zu achtzehn Grad.";
  assert.equal(canBeFine(text, 0), false);
  assert.equal(canBeFine(text, 10), true);
  assert.ok(breath("Ja.") < 1 && breath("x".repeat(160)) > 1);
});
