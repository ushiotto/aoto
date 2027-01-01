// 曲の途中の、テンポの変化: 目盛りの上の旗と、下の欄。進み方の計算は songTempo.ts。DOM に依存しない。
import { LIMITS } from "../parameters";
import type { Project, TempoChange } from "../types";
import type { Intent, ScreenCommand } from "./action";
import { dropFlag, pulledTo, spotsIn, type FlagHold, type Spot } from "./rulerFlags";
import { lineAfter, lineNear } from "./songLines";
import { linesOf, type Scale } from "./songRuler";
import { bpmAt, tempoChangesOf, tempoOf } from "./songTempo";
import { meterOf, type SongMeter } from "./timed";
import type { Direction } from "./trackCommands";
import { formatPosition, parsePosition } from "./transport";

export type Tempos = readonly TempoChange[];

/** 旗と上の帯に書くテンポ: 小数 2 桁までで、うしろの 0 は書かない。 */
export const shortTempo = (bpm: number): string => String(Number(bpm.toFixed(2)));

/** 2 つの拍が、並べて置けないほど近いか (アプリの決まりと同じ)。 */
const crowds = (a: number, b: number): boolean => Math.abs(a - b) < LIMITS.tempo_stretch_beats;

/** `at` に置けない: そこか、すぐそばに、もうある変化の拍。無ければ undefined。 */
export const tempoNear = (changes: Tempos, at: number): number | undefined =>
  changes.find((one) => one.at === at || crowds(one.at, at))?.at;

/** `at` に、送るときにそこで続いているテンポの変化を置く (数は、置いてから変える)。もうあれば null。 */
export const addTempo =
  (at: number): Intent =>
  (project) =>
    tempoNear(tempoChangesOf(project), at) === undefined
      ? { type: "tempo_change_set", at, bpm: bpmAt(tempoOf(project), at) }
      : null;

/** `at` の変化のテンポを 1 BPM 動かす (範囲の外は、アプリが断る)。 */
export const stepTempoAt =
  (at: number, direction: Direction): Intent =>
  (project) => {
    const own = tempoChangesOf(project).find((one) => one.at === at);
    return own ? { type: "tempo_change_set", at, bpm: own.bpm + direction } : null;
  };

/** `at` の変化を、打ったテンポにする。数として読めなければ null。 */
export function typedTempoAt(at: number, typed: string): ScreenCommand | null {
  const text = typed.trim();
  return /^\d{1,4}(\.\d{1,6})?$/u.test(text) ? { type: "tempo_change_set", at, bpm: Number(text) } : null;
}

export const removeTempo = (at: number): ScreenCommand => ({ type: "tempo_change_remove", at });

/** `from` の変化を、書いた位置へ移す。読めないか、動かないなら null。 */
export function moveTempo(from: number, text: string): ScreenCommand | null {
  const to = parsePosition(text);
  return to === null || to === from ? null : { type: "tempo_change_move", from, to };
}

/** 掴んでいる、テンポの旗。 */
export type TempoHold = FlagHold<TempoChange>;

/** `x` まで引いた。曲の線に合わせる。曲の頭へは行かず、ほかの変化に近すぎる線は飛ばす (手前で置けたところに残る)。 */
export function pullTempo(hold: TempoHold, { x, fine }: { x: number; fine: boolean }, scale: Scale): TempoHold {
  const beat = pulledTo(hold, x, scale);
  if (beat === null) return hold;
  const lines = linesOf(scale, fine);
  const to = lineNear(lines, beat) || lineAfter(lines, 0);
  const isCrowded = hold.all.some(({ at }) => at !== hold.from && crowds(at, to));
  return { ...hold, to: isCrowded ? (hold.to ?? hold.from) : to };
}

export const dropTempo = (hold: TempoHold) => dropFlag(hold, (from, to) => ({ type: "tempo_change_move", from, to }));

/** 目盛りの上の、テンポの旗。 */
export interface TempoFlag extends Spot {
  bpm: number;
  /** 始まる位置 (小節:拍:tick)。 */
  place: string;
}

export const tempoFlagsIn = (
  { seen, width, meter }: Scale,
  changes: Tempos,
  hold: TempoHold | null = null,
): TempoFlag[] =>
  spotsIn(seen, width, changes, hold).map((spot) =>
    Object.assign(spot, { bpm: spot.own.bpm, place: formatPosition(spot.at, meter) }),
  );

/** 下の欄に出す、変化の場所とテンポと、その読み方を決めるもの。 */
export function tempoFields(project: Project, { at, bpm }: TempoChange) {
  const meter: SongMeter = meterOf(project);
  return { place: formatPosition(at, meter), bpm: String(bpm), on: `${at} ${bpm}` };
}

/** 再生位置 `beats` で鳴るテンポのうち、曲の頭と違うもの。同じなら空。 */
export function tempoNow(project: Project, beats: number): string {
  const song = tempoOf(project);
  const now = bpmAt(song, beats);
  return now === song[0].bpm ? "" : shortTempo(now);
}
