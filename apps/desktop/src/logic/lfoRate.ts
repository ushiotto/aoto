// LFO の速さの名前。アプリが持つのは、1 周の拍数 (4 分音符が 1) か、1 秒に回る数だけ: 小節や付点は、いまの拍子での読み方。
import type { LfoRate, Project, TimeSignature } from "../types";
import { signatureAtStart } from "./timed";

export interface NamedRate {
  /** `1/8T` (三連)、`1/8D` (付点)、`2 小節`。 */
  name: string;
  beats: number;
}

const NOTES = [16, 8, 4, 2];
const BARS = [1, 2, 4, 8];
/** アプリの受け取る範囲 (Rust の `LFO_BEATS` と `LFO_HZ`)。 */
const MOST_BEATS = 256;
const SAME = 1e-9;
const same = (a: number, b: number) => Math.abs(a - b) <= SAME * Math.max(1, Math.abs(b));

export const barOf = ({ numerator, denominator }: TimeSignature): number => (numerator * 4) / denominator;

/** 曲の頭の 1 小節 (拍)。LFO は曲に置かれていないので、曲の頭の拍子で読む。 */
export const barAtStart = (project: Pick<Project, "transport">): number => barOf(signatureAtStart(project));

/** 名前で選べる速さ。短い順。同じ長さに名前が 2 つあれば (3/4 拍子の付点 2 分音符と 1 小節)、小節で呼ぶ。 */
export function rateChoices(signature: TimeSignature): readonly NamedRate[] {
  const bars = BARS.map((count) => ({ name: `${count} 小節`, beats: count * barOf(signature) }));
  const notes = NOTES.flatMap((part) => {
    const beats = 4 / part;
    return [
      { name: `1/${part}T`, beats: (beats * 2) / 3 },
      { name: `1/${part}`, beats },
      { name: `1/${part}D`, beats: beats * 1.5 },
    ];
  });
  return [...notes.filter(({ beats }) => !bars.some((bar) => same(bar.beats, beats))), ...bars]
    .filter(({ beats }) => beats <= MOST_BEATS)
    .toSorted((a, b) => a.beats - b.beats);
}

/** 打ち込む欄に出す数。小数は 4 桁まで。 */
export const rateNumber = (value: number): string => String(Number(value.toFixed(4)));

/** いまの拍子で名前のある速さなら、その名前。 */
export const namedRate = (rate: LfoRate, signature: TimeSignature): NamedRate | null =>
  "beats" in rate ? (rateChoices(signature).find(({ beats }) => same(rate.beats, beats)) ?? null) : null;

/** 速さの読み。名前のない長さは、名前を作らずに、拍で言う。 */
export function rateText(rate: LfoRate, signature: TimeSignature): string {
  if ("hz" in rate) return `${rateNumber(rate.hz)} Hz`;
  return namedRate(rate, signature)?.name ?? `${rateNumber(rate.beats)} 拍`;
}

export type RateUnit = "beats" | "hz";

/** いまの速さを、もう一方の単位で打ち始めるときの数。テンポ `tempo` で、同じ長さになる。 */
export function rateIn(unit: RateUnit, rate: LfoRate, tempo: number): string {
  if (unit === "hz") return rateNumber("hz" in rate ? rate.hz : tempo / 60 / rate.beats);
  return rateNumber("beats" in rate ? rate.beats : tempo / 60 / rate.hz);
}

/** 打った数。0 より大きい数でなければ null (範囲は、アプリが確かめて、理由を言う)。 */
export function typedRate(unit: RateUnit, typed: string): LfoRate | null {
  const value = typed.trim() === "" ? Number.NaN : Number(typed);
  if (!Number.isFinite(value) || value <= 0) return null;
  return unit === "hz" ? { hz: value } : { beats: value };
}

export const sameRate = (a: LfoRate, b: LfoRate): boolean =>
  "hz" in a ? "hz" in b && a.hz === b.hz : "beats" in b && a.beats === b.beats;
