// 見つけた音を、一覧からスロットへ運ぶドラッグ。置けるところは、ボタンと同じ決まり (src/logic/foundImport.ts)。DOM に依存しない。
import type { Project, Scene, SoundEntry, Track, TrackId } from "../types";
import { DRAG_THRESHOLD, type Pointing, type SlotMark } from "./clipMoves";
import { foundTargets, sourceTarget, unusable, type FoundTarget } from "./foundImport";
import { isPlaceThere, padTarget, whyNoPad, type PadLanding, type PadPlace } from "./foundPads";
import type { SourceLanding } from "./foundSource";
import { plain } from "./plainText";
import { isSelected, isSlotThere, type Slot } from "./slots";
import { soundRow } from "./sounds";
import type { Spots } from "./spread";

/** 運んでいるものの下にある、スロットかパッドのマス。 */
export interface Under {
  over: Slot | null;
  pad: PadPlace | null;
}

/** 掴んでいる音。`from` は、押しただけのあいだの、押したところ。`over`・`pad`・`source` は、運んでいるあいだの、ポインターの下のスロット・パッドのマス・音源の中身。 */
export interface FoundHold extends Under {
  sound: SoundEntry;
  /** 掴んだときの文書。 */
  document: string;
  from: Pointing["point"] | null;
  /** 下にある、デバイスの欄に開いている音源の中身 (サンプラーかウェーブテーブル) のトラック。 */
  source: TrackId | null;
}

/** 一覧の `sound` を押した。使えない音なら null (掴めない)。 */
export const gripSound = (sound: SoundEntry, document: string, from: Pointing["point"]): FoundHold | null =>
  unusable({ sound, at: 0, state: "here" }) === null
    ? { sound, document, from, over: null, pad: null, source: null }
    : null;

export const isCarried = ({ from }: FoundHold): boolean => from === null;

const isOver = (a: Slot | null, b: Slot | null) => a?.track === b?.track && a?.scene === b?.scene;
const isOn = (a: PadPlace | null, b: PadPlace | null) =>
  a?.track === b?.track && a?.note === b?.note && a?.pad === b?.pad;

/** ポインターが動いた・下のものが動いた。何も変わらなければ、同じ `hold` を返す (描き直さない)。 */
export function foundOver(hold: FoundHold, { point, over, pad = null, source = null }: Pointing): FoundHold {
  const { from } = hold;
  if (from !== null && Math.hypot(point.x - from.x, point.y - from.y) < DRAG_THRESHOLD) return hold;
  const isSame = from === null && isOver(over, hold.over) && isOn(pad, hold.pad) && source === hold.source;
  return isSame ? hold : { ...hold, from: null, over, pad, source };
}

/** 下のスロットかパッドが、見せていたもののままか。 */
export const isStillThere = (project: Project, { over, pad }: Under): boolean =>
  (pad === null || isPlaceThere(project, pad)) && (over === null || isSlotThere(project, over));

/** まだ掴んでいられるもの。文書が替わった・音が一覧からいなくなった・下のスロットかパッドが、見せていたものでなくなったら、null。 */
export function liveFound(
  hold: FoundHold,
  { document, project }: { document: string; project: Project },
  sounds: readonly SoundEntry[],
): FoundHold | null {
  const { sound } = hold;
  const isThere = sounds.some(({ path, seen }) => path === sound.path && seen === sound.seen);
  // 音源が替わったら、その中身は、もう音の入るところではない。
  const isSource = hold.source === null || sourceTarget(project, hold.source) !== null;
  return hold.document === document && isThere && isSource && isStillThere(project, hold) ? hold : null;
}

/** 運んでいる音と、いまの行き先。 */
export interface Arrival {
  /** 行き先のスロットに出す文字。サンプラーに入るなら、そう言う。 */
  label: string;
  /** 読み上げる言葉。 */
  words: string;
  at: Slot | null;
  pad: PadPlace | null;
  /** 下にある、音源の中身のトラック。Finder からのファイルでは、見ない。 */
  source?: TrackId | null;
  /** 離したら入るところ。入れられないか、スロット・パッド・音源の中身の上にいなければ null。 */
  target: FoundTarget | null;
  /** いくつもの音を運んでいるなら、入るところと、その音の名前 (入る順)。 */
  spots?: Spots & { names: readonly string[] };
}

/** 運んでいる音 (押しただけなら null)。`busy` は、前の取り込みが終わっていないか。 */
export function arrivalOf(project: Project, hold: FoundHold | null, busy: boolean): Arrival | null {
  if (hold === null || !isCarried(hold)) return null;
  const { sound, over: at, pad, source } = hold;
  const name = plain(soundRow(sound).name);
  if (source !== null) return { ...arrivalIn(sourceTarget(project, source), name, hold, busy), source };
  const none = { label: "", at, pad, source, target: null };
  if (at === null && pad === null) return { ...none, words: `「${name}」を取り込む先を選んでいます (Esc でやめる)` };
  return { ...arrivalAt(project, name, hold, busy), source };
}

/** 運んでいる音の札の頭。ここに無いところ (スロット) には、足す印。 */
const MARKS: Partial<Record<FoundTarget["what"], string>> = { sampler: "サンプラー ←", table: "ウェーブテーブル ←" };

/** 「`name`」を、下のスロットかパッドへ持ってきたところ。`busy` は、前の取り込みが終わっていないか。 */
export function arrivalAt(project: Project, name: string, { over: at, pad }: Under, busy: boolean): Arrival {
  const none = { label: "", at, pad, target: null };
  if (pad !== null && !busy) {
    const target = padTarget(project, pad);
    return target === null
      ? { ...none, words: whyNoPad(project, pad) }
      : { ...none, words: `「${name}」を ${target.label} に取り込む`, target };
  }
  const target = foundTargets(project, at).find(
    ({ what }) => what === "slot" || what === "sampler" || what === "table",
  );
  return arrivalIn(target ?? null, name, { over: at, pad }, busy);
}

/** 「`name`」を、`target` へ持ってきたところ。null なら、置けないところ。 */
function arrivalIn(target: FoundTarget | null, name: string, { over: at, pad }: Under, busy: boolean): Arrival {
  const none = { label: "", at, pad, target: null };
  if (busy) return { ...none, words: "まだ取り込めません: 前の取り込みが終わるのを待っています" };
  if (target === null) {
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
export function droppedAt(arrival: Arrival | null, { over, pad = null, source = null }: Pointing): FoundTarget | null {
  if (arrival === null || !isOver(over, arrival.at) || !isOn(pad, arrival.pad)) return null;
  return arrival.source === undefined || arrival.source === source ? arrival.target : null;
}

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

/** 音源の中身に重ねて見せること。置けないなら、そのわけを書く: 欄には、読み上げの言葉が見えない。 */
export function sourceLanding(arrival: Arrival | null): SourceLanding | null {
  const track = arrival?.source ?? null;
  if (arrival === null || track === null) return null;
  const isRefused = arrival.target === null;
  return { track, label: isRefused ? arrival.words : arrival.label, isRefused };
}
