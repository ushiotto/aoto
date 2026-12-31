// ノートの形を変える操作: 2 倍・半分・逆順・上下の反転。どこへ動くかはアプリが決める。ここは、することがあるかだけを見る。DOM に依存しない。
import type { Note, NoteTransform } from "../types";
import type { ScreenCommand } from "./action";
import { named, refs, type ClipTarget } from "./rollDrag";

/** 丸めでしかない差は、ずれに数えない。 */
const isSame = (a: number, b: number): boolean => Math.abs(a - b) < 1e-9;

/** `how` のとおりに変えても、どれも動かないか: 真ん中で折り返しても同じ並びの逆順と、高さが 1 つだけの反転。 */
function stays(notes: readonly Note[], how: NoteTransform): boolean {
  if (how === "invert") return new Set(notes.map(({ pitch }) => pitch)).size < 2;
  if (how !== "reverse") return false;
  const ends = Math.min(...notes.map(({ start }) => start)) + Math.max(...notes.map((own) => own.start + own.length));
  return notes.every(({ start, length }) => isSame(start + start + length, ends));
}

/** `notes` の形を変える。どれも動かないなら null: 何も変えない依頼は、続いているジェスチャーを切るだけなので、送らない。 */
export const transformCommand = (
  target: ClipTarget,
  notes: readonly Note[],
  how: NoteTransform,
): ScreenCommand | null =>
  stays(notes, how) ? null : { type: "notes_transform", ...refs(target), notes: named(notes), how };
