// 音から表を切る範囲の、両端のつまみ。範囲は、切るまで画面だけのもの (CLI は `--start` と `--end`)。React にも Tauri にも依存しない。
import { gripLeft } from "./waveform";
import { secondsText } from "./sampler";
import type { CutChoices } from "./tableCut";

export type RangeSide = "start" | "end";

/** 音の全体と、その中の範囲 (フレーム)。 */
export interface CutRange {
  frames: number;
  rate: number;
  start: number;
  end: number;
}

export const rangeOf = ({ start, end }: CutChoices, { frames, rate }: Pick<CutRange, "frames" | "rate">): CutRange => ({
  frames,
  rate,
  start: Math.min(start ?? 0, frames),
  end: Math.min(end ?? frames, frames),
});

/** 片方の端を `to` へ。もう片方は越えず、音の端なら「端まで」(null) にする。 */
export function placed(
  range: CutRange,
  side: RangeSide,
  to: number,
): Pick<CutChoices, "start"> | Pick<CutChoices, "end"> {
  const at = Math.round(to);
  if (side === "start") {
    const start = Math.max(0, Math.min(at, range.end - 1));
    return { start: start === 0 ? null : start };
  }
  const end = Math.min(range.frames, Math.max(at, range.start + 1));
  return { end: end === range.frames ? null : end };
}

/** 矢印 1 回ぶん: 音の長さの 1/100。細かくなら 1/1000。 */
export const stepped = (range: CutRange, side: RangeSide, direction: 1 | -1, fine: boolean) =>
  placed(range, side, range[side] + direction * Math.max(1, Math.round(range.frames / (fine ? 1000 : 100))));

/** 掴んだところから、`dx` ピクセル動かした。 */
export const dragged = (range: CutRange, side: RangeSide, dx: number, width: number) =>
  placed(range, side, range[side] + (width > 0 ? (dx / width) * range.frames : 0));

const NAMES: Readonly<Record<RangeSide, string>> = { start: "切り始め", end: "切り終わり" };

export interface RangeGrip {
  side: RangeSide;
  name: string;
  left: string;
  value: number;
  most: number;
  /** 読み上げ。 */
  text: string;
}

export const gripOf = (range: CutRange, side: RangeSide): RangeGrip => ({
  side,
  name: NAMES[side],
  left: gripLeft(range[side] / range.frames),
  value: range[side],
  most: range.frames,
  text: `${secondsText(range[side] / range.rate)} (${range[side]} フレーム)`,
});
