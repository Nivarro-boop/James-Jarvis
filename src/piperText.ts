export interface PiperAlphabet {
  num_symbols: number;
  phoneme_id_map: Record<string, number[]>;
}

/** eSpeak liest „James“ sonst als „Jahmes“. Gilt auch für Martin, Lena und Jonas. */
export function espeakText(text: string): string {
  return text.replace(/(?<![\p{L}\p{N}])James(?![\p{L}\p{N}])/gu, "Dschejms");
}

/**
 * Das WebAssembly verwendet die neuere Piper-Lauttabelle. Kerstin kennt nur 130 Zeichen
 * und braucht für „ich“ ein einzelnes ç statt c + kombinierender Cedille (ID 140).
 * Nur bei inkompatiblen Lauten die IDs mit der Tabelle der gewählten Stimme neu aufbauen.
 */
export function piperIds({ ids, ipa }: { ids: number[]; ipa: string }, config: PiperAlphabet): number[] {
  const clean = ipa.replace(/(?<=\S)\?\?(?=\p{L})/gu, "ʊɐ"); // „Burg“ wie bei den Kokoro-Stimmen
  if (clean === ipa && ids.every(id => id >= 0 && id < config.num_symbols)) return ids;
  const map = config.phoneme_id_map;
  const result: number[] = [];
  for (const sentence of clean.normalize("NFC").split(/(?<=[.!?])(?=\S)/u)) {
    const body: number[] = [];
    for (const sound of sentence) {
      const codes = map[sound];
      if (codes) body.push(...codes, ...map["_"]);
    }
    if (body.length) result.push(...map["^"], ...map["_"], ...body, ...map["$"]);
  }
  if (!result.length || result.some(id => id < 0 || id >= config.num_symbols)) throw new Error("Die Lautschrift passt nicht zur Stimme.");
  return result;
}
