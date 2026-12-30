// Finder から運んできた音声ファイル。置けるところは、見つけた音を運ぶときと同じ決まり (src/logic/foundDrag.ts) で、
// スロットでもパッドでもないところなら、取り込むだけ。DOM に依存しない。
import { fileName } from "./cli";
import type { Pointing } from "./clipMoves";
import { arrivalAt, isStillThere, type Arrival, type Under } from "./foundDrag";
import { foundTargets } from "./foundImport";
import { isMidiPath } from "./midiFile";
import { plain } from "./plainText";
import { openBlank } from "./slots";
import type { View } from "../types";

/** 窓の上に来ているファイル。 */
export interface FileHold extends Under {
  /** 来たときの文書。 */
  document: string;
  paths: readonly string[];
}

/** `paths` を持って、そこに来た。 */
export const filesAt = (paths: readonly string[], document: string, { over, pad = null }: Pointing): FileHold => ({
  document,
  paths,
  over,
  pad,
});

/** まだ見せていられるもの。文書が替わったか、下のスロットかパッドが、見せていたものでなくなったら、null。 */
export const liveFiles = (hold: FileHold, { document, project }: View): FileHold | null =>
  hold.document === document && isStillThere(project, hold) ? hold : null;

/** MIDI ファイルの行き先: ノートを置ける空のスロットだけ。落とすと、トラックを選ぶダイアログが開く。 */
function midiArrival(project: View["project"], name: string, { over: at, pad }: FileHold, busy: boolean): Arrival {
  const none = { label: "", at, pad, target: null };
  if (busy) return { ...none, words: "まだ読めません: 前の仕事が終わるのを待っています" };
  const blank = openBlank(project, at);
  if (blank === null)
    return { ...none, words: "ここには置けません: MIDI ファイルは、ノートのトラックの空のスロットに落とします" };
  const label = `${plain(blank.track.name)} › シーン ${String(blank.slot.number)}`;
  const words = `「${name}」のトラックを選んで、${label} に置く`;
  return { label: `＋ ${name}`, words, at, pad, target: { what: "midi", label, title: words } };
}

/** 運んできたファイルの行き先。`busy` は、進んでいる仕事が終わっていないか。 */
export function filesArrival({ project }: View, hold: FileHold | null, busy: boolean): Arrival | null {
  if (hold === null) return null;
  const { paths, over: at, pad } = hold;
  const [path] = paths;
  const none = { label: "", at, pad, target: null };
  if (path === undefined || paths.length > 1)
    return { ...none, words: `1 度に取り込めるのは、ファイル 1 つです (いま ${String(paths.length)} 個)` };
  const name = plain(fileName(path));
  if (isMidiPath(path)) return midiArrival(project, name, hold, busy);
  if (at !== null || pad !== null || busy) return arrivalAt(project, name, hold, busy);
  const target = foundTargets(project, null).find(({ what }) => what === "project") ?? null;
  return { ...none, words: `「${name}」を取り込み、プロジェクトの音声ファイルに加える (どこにも置かない)`, target };
}
