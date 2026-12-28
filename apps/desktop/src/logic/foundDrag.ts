// 見つけた音を、一覧からスロットへ運ぶドラッグ。置けるところは、ボタンと同じ決まり (src/logic/foundImport.ts)。DOM に依存しない。
import type { Project, Scene, SoundEntry, Track } from "../types";
import { DRAG_THRESHOLD, type Pointing, type SlotMark } from "./clipMoves";
import { foundTargets, unusable, type FoundTarget } from "./foundImport";
import { plain } from "./plainText";
import { isSelected, slotAt, type Slot } from "./slots";
import { soundRow } from "./sounds";

/** 掴んでいる音。`from` は、押しただけのあいだの、押したところ。`over` は、運んでいるあいだの、ポインターの下のスロット。 */
export interface FoundHold {
  sound: SoundEntry;
  /** 掴んだときの文書。 */
  document: string;
  from: Pointing["point"] | null;
  over: Slot | null;
}

/** 一覧の `sound` を押した。使えない音なら null (掴めない)。 */
export const gripSound = (sound: SoundEntry, document: string, from: Pointing["point"]): FoundHold | null =>
  unusable({ sound, at: 0, state: "here" }) === null ? { sound, document, from, over: null } : null;

export const isCarried = ({ from }: FoundHold): boolean => from === null;

const isOver = (a: Slot | null, b: Slot | null) => a?.track === b?.track && a?.scene === b?.scene;

/** ポインターが動いた・下のものが動いた。何も変わらなければ、同じ `hold` を返す (描き直さない)。 */
export function foundOver(hold: FoundHold, { point, over }: Pointing): FoundHold {
  const { from } = hold;
  if (from !== null && Math.hypot(point.x - from.x, point.y - from.y) < DRAG_THRESHOLD) return hold;
  return from === null && isOver(over, hold.over) ? hold : { ...hold, from: null, over };
}

/** まだ掴んでいられるもの。文書が替わった・音が一覧からいなくなった・下のスロットが消えたら、null。 */
export function liveFound(
  hold: FoundHold,
  { document, project }: { document: string; project: Project },
  sounds: readonly SoundEntry[],
): FoundHold | null {
  const { sound, over } = hold;
  const isThere = sounds.some(({ path, seen }) => path === sound.path && seen === sound.seen);
  if (hold.document !== document || !isThere) return null;
  return over === null || slotAt(project, over) !== null ? hold : null;
}

/** 運んでいる音と、いまの行き先。 */
export interface Arrival {
  /** 行き先のスロットに出す文字。サンプラーに入るなら、そう言う。 */
  label: string;
  /** 読み上げる言葉。 */
  words: string;
  at: Slot | null;
  /** 離したら入るところ。入れられないか、スロットの上にいなければ null。 */
  target: FoundTarget | null;
}

/** 運んでいる音 (押しただけなら null)。`busy` は、前の取り込みが終わっていないか。 */
export function arrivalOf(project: Project, hold: FoundHold | null, busy: boolean): Arrival | null {
  if (hold === null || !isCarried(hold)) return null;
  const { sound, over: at } = hold;
  const name = plain(soundRow(sound).name);
  const none = { label: "", at, target: null };
  if (at === null) return { ...none, words: `「${name}」を取り込む先を選んでいます (Esc でやめる)` };
  if (busy) return { ...none, words: "まだ取り込めません: 前の取り込みが終わるのを待っています" };
  const target = foundTargets(project, at).find(({ what }) => what === "slot" || what === "sampler");
  if (target === undefined) {
    return { ...none, words: "ここには置けません: 音は、オーディオトラックの空のスロットか、サンプラーに入ります" };
  }
  const label = target.what === "sampler" ? `サンプラー ← ${name}` : `＋ ${name}`;
  return { label, words: `「${name}」を ${target.label} に取り込む`, at, target };
}

/** 離したときに入れるところ。離したところが、見せていた行き先と違えば null: 見せていないことは、しない。 */
export const droppedAt = (arrival: Arrival | null, { over }: Pointing): FoundTarget | null =>
  arrival !== null && isOver(over, arrival.at) ? arrival.target : null;

/** スロットに重ねて見せること。 */
export function arrivalMark(arrival: Arrival | null, track: Track, scene: Scene): SlotMark | null {
  if (arrival === null || !isSelected(arrival.at, track, scene)) return null;
  return arrival.target === null ? "refused" : "landing";
}
