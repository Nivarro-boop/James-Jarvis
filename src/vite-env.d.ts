/// <reference types="vite/client" />

/** Lautschrift (espeak-ng) für Piper; Alias in vite.config.ts. */
declare module "piper-phonemize" {
  export function createPiperPhonemize(options: {
    print: (line: string) => void;
    printErr: (line: string) => void;
    locateFile: (url: string) => string;
  }): Promise<{ callMain(args: string[]): number }>;
}
