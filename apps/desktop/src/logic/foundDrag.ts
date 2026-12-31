// 見つけた音を、一覧からスロットへ運ぶドラッグ。置けるところは、ボタンと同じ決まり (src/logic/foundImport.ts)。DOM に依存しない。
import type { Project, Scene, SoundEntry, Track } from "../types";
import { DRAG_THRESHOLD, type Pointing, type SlotMark } from "./clipMoves";
import { foundTargets, unusable, type FoundTarget } from "./foundImport";
import { isPlaceThere, PADS_FULL, padTarget, type PadLanding, type PadPlace } from "./foundPads";
import { plain } from "./plainText";
import { isSelected, slotAt, type Slot } from "./slots";
import { soundRow } from "./sounds";
import type { Spots } from "./spread";

/** 運んでいるものの下にある、スロットかパッドのマス。 */
export interface Under {
  over: Slot | null;
  pad: PadPlace | null;
}

/** 掴んでいる音。`from` は、押しただけのあいだの、押したところ。`over` と `pad` は、運んでいるあいだの、ポインターの下のスロットかパッドのマス。 */
export interface FoundHold extends Under {
  sound: SoundEntry;
  /** 掴んだときの文書。 */
  document: string;
  from: Pointing["point"] | null;
}

/** 一覧の `sound` を押した。使えない音なら null (掴めない)。 */
export const gripSound = (sound: SoundEntry, document: string, from: Pointing["point"]): FoundHold | null =>
  unusable({ sound, at: 0, state: "here" }) === null ? { sound, document, from, over: null, pad: null } : null;

export const isCarried = ({ from }: FoundHold): boolean => from === null;

const isOver = (a: Slot | null, b: Slot | null) => a?.track === b?.track && a?.scene === b?.scene;
const isOn = (a: PadPlace | null, b: PadPlace | null) =>
  a?.track === b?.track && a?.note === b?.note && a?.pad === b?.pad;

/** ポインターが動いた・下のものが動いた。何も変わらなければ、同じ `hold` を返す (描き直さない)。 */
export function foundOver(hold: FoundHold, { point, over, pad = null }: Pointing): FoundHold {
  const { from } = hold;
  if (from !== null && Math.hypot(point.x - from.x, point.y - from.y) < DRAG_THRESHOLD) return hold;
  return from === null && isOver(over, hold.over) && isOn(pad, hold.pad) ? hold : { ...hold, from: null, over, pad };
}

/** 下のスロットかパッドが、見せていたもののままか。 */
export const isStillThere = (project: Project, { over, pad }: Under): boolean =>
  (pad === null || isPlaceThere(project, pad)) && (over === null || slotAt(project, over) !== null);

/** まだ掴んでいられるもの。文書が替わった・音が一覧からいなくなった・下のスロットかパッドが、見せていたものでなくなったら、null。 */
export function liveFound(
  hold: FoundHold,
  { document, project }: { document: string; project: Project },
  sounds: readonly SoundEntry[],
): FoundHold | null {
  const { sound } = hold;
  const isThere = sounds.some(({ path, seen }) => path === sound.path && seen === sound.seen);
  return hold.document === document && isThere && isStillThere(project, hold) ? hold : null;
}

/** 運んでいる音と、いまの行き先。 */
export interface Arrival {
  /** 行き先のスロットに出す文字。サンプラーに入るなら、そう言う。 */
  label: string;
  /** 読み上げる言葉。 */
  words: string;
  at: Slot | null;
  pad: PadPlace | null;
  /** 離したら入るところ。入れられないか、スロットかパッドの上にいなければ null。 */
  target: FoundTarget | null;
  /** いくつもの音を運んでいるなら、入るところと、その音の名前 (入る順)。 */
  spots?: Spots & { names: readonly string[] };
}

/** 運んでいる音 (押しただけなら null)。`busy` は、前の取り込みが終わっていないか。 */
export function arrivalOf(project: Project, hold: FoundHold | null, busy: boolean): Arrival | null {
  if (hold === null || !isCarried(hold)) return null;
  const { sound, over: at, pad } = hold;
  const name = plain(soundRow(sound).name);
  const none = { label: "", at, pad, target: null };
  if (at === null && pad === null) return { ...none, words: `「${name}」を取り込む先を選んでいます (Esc でやめる)` };
  return arrivalAt(project, name, hold, busy);
}

/** 運んでいる音の札の頭。ここに無いところ (スロット) には、足す印。 */
const MARKS: Partial<Record<FoundTarget["what"], string>> = { sampler: "サンプラー ←", table: "ウェーブテーブル ←" };

/** 「`name`」を、下のスロットかパッドへ持ってきたところ。`busy` は、前の取り込みが終わっていないか。 */
export function arrivalAt(project: Project, name: string, { over: at, pad }: Under, busy: boolean): Arrival {
  const none = { label: "", at, pad, target: null };
  if (busy) return { ...none, words: "まだ取り込めません: 前の取り込みが終わるのを待っています" };
  if (pad !== null) {
    const target = padTarget(project, pad);
    return target === null
      ? { ...none, words: PADS_FULL }
      : { ...none, words: `「${name}」を ${target.label} に取り込む`, target };
  }
  const target = foundTargets(project, at).find(
    ({ what }) => what === "slot" || what === "sampler" || what === "table",
  );
  if (target === undefined) {
    return {
      ...none,
      words:
        "ここには置けません: 音は、オーディオトラックの空のスロットか、サンプラーか、ウェーブテーブルか、ドラムのパッドに入ります",
    };
  }
  const label = `${MARKS[target.what] ?? "＋"} ${name}`;
  return { label, words: `「${name}」を ${target.label} に取り込む`, at, pad, target };
}

/** 離したときに入れるところ。離したところが、見せていた行き先と違えば null: 見せていないことは、しない。 */
export const droppedAt = (arrival: Arrival | null, { over, pad = null }: Pointing): FoundTarget | null =>
  arrival !== null && isOver(over, arrival.at) && isOn(pad, arrival.pad) ? arrival.target : null;

/** スロットに重ねて見せること。 */
export function arrivalMark(arrival: Arrival | null, track: Track, scene: Scene): SlotMark | null {
  if (arrival === null) return null;
  if (arrival.spots !== undefined)
    return arrival.spots.track === track.id && arrival.spots.scenes.includes(scene.id) ? "landing" : null;
  if (!isSelected(arrival.at, track, scene)) return null;
  return arrival.target === null ? "refused" : "landing";
}

/** 行き先のスロットに出す文字。いくつもの音なら、そのスロットに入る音の名前。 */
export function arrivalLabel({ label, spots }: Arrival, scene: Scene): string {
  const name = spots?.names[spots.scenes.indexOf(scene.id)];
  return name === undefined ? label : `＋ ${name}`;
}

/** パッドのマス目に重ねて見せること。 */
export function padLanding(arrival: Arrival | null): PadLanding | null {
  const place = arrival?.pad ?? null;
  if (place === null) return null;
  const notes = arrival?.spots?.notes;
  return { place, isRefused: arrival?.target === null, ...(notes !== undefined && { notes }) };
}
