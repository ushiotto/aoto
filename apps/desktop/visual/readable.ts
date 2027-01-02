import type { DocumentScript, Stage } from "./stage";

/** 読み込んである音から、画面が自分で読むものと、録音の入力に届いている音。 */
export const readable = (script?: DocumentScript): Pick<Stage, "outlines" | "tables" | "tempos" | "input"> => ({
  outlines: script?.outlines ?? [],
  tables: script?.tables ?? [],
  tempos: script?.tempos ?? [],
  ...(script?.input && { input: script.input }),
});
