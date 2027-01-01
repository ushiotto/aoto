import type { DocumentScript, Stage } from "./stage";

/** 読み込んである音から、画面が自分で読むもの。 */
export const readable = (script?: DocumentScript): Pick<Stage, "outlines" | "tables" | "tempos"> => ({
  outlines: script?.outlines ?? [],
  tables: script?.tables ?? [],
  tempos: script?.tempos ?? [],
});
