// 曲の目盛りの線の並び。拍子が途中で変わるので、線の間は、どこでも同じではない: 線の場所は、いつもここに聞く。DOM に依存しない。
// 小節ごとの線は、アプリの `Meter::at_or_after` / `at_or_before` と同じ (答え合わせ: src/test/positions.test.ts)。
import type { TimeSignature } from "../types";
import type { SignatureStretch, SongMeter } from "./timed";
import type { Sight } from "./window";

/** 線どうしの、いちばん狭い間 (px)。小節の番号が重ならない幅。 */
export const NARROWEST = 48;

/** 線の引き方。`bars` 小節ごと (番号は、曲の頭から数える) か、null なら拍ごと。拍子の変わるところは、いつも小節の頭。 */
export interface Lines {
  readonly meter: SongMeter;
  readonly bars: number | null;
}

/** 線 1 本。小節の頭なら、その番号 (1 始まり)。 */
export interface Line {
  beat: number;
  bar: number | null;
}

/** 2 進の小数の誤差で、いまいる線を「次」と数えない (線の間を 1 として)。 */
const EDGE = 1e-6;
/** 1 小節の長さ (拍)。 */
export const barOf = ({ numerator, denominator }: TimeSignature): number => (numerator * 4) / denominator;
const unitOf = ({ denominator }: TimeSignature): number => 4 / denominator;

/** 拍子の変わらないひと続きの線: `origin` から `step` ごとに、`until` の手前まで。 */
interface Run {
  origin: number;
  step: number;
  until: number;
  barAt: (count: number) => number | null;
}

const stretches = ({ atStart, later }: SongMeter): readonly SignatureStretch[] => [
  { start: 0, bar: 1, signature: atStart },
  ...later,
];

/** 前から順の、ひと続きごとの線。 */
function runsOf({ meter, bars }: Lines): Run[] {
  const all = stretches(meter);
  return all.map(({ start, bar, signature }, at) => {
    const until = all[at + 1]?.start ?? Infinity;
    if (bars === null) {
      const { numerator } = signature;
      const barAt = (count: number) => (count % numerator === 0 ? bar + count / numerator : null);
      return { origin: start, step: unitOf(signature), until, barAt };
    }
    // 曲の頭から数えて、`bars` で割り切れる最初の小節から。
    const first = Math.ceil((bar - 1) / bars) * bars;
    const origin = start + (first - (bar - 1)) * barOf(signature);
    return { origin, step: bars * barOf(signature), until, barAt: (count) => first + count * bars + 1 };
  });
}

const lineOf = ({ origin, step, barAt }: Run, count: number): Line => ({
  beat: origin + count * step,
  bar: barAt(count),
});
/** ひと続きの、最後の線が何本めか。1 本も無ければ -1。 */
const lastOf = ({ origin, step, until }: Run): number => Math.ceil((until - origin) / step) - 1;

/** `beat` より先の、最初の線。 */
function next(runs: readonly Run[], beat: number): Line {
  for (const run of runs) {
    const count = Math.max(0, Math.floor((beat - run.origin) / run.step + EDGE) + 1);
    if (count <= lastOf(run)) return lineOf(run, count);
  }
  // 最後のひと続きに、終わりは無い。
  return { beat, bar: null };
}

/** 後ろから順に、`countIn` 本めまでにある線。1 本も無ければ、曲の頭。 */
function lastBy(runs: readonly Run[], countIn: (run: Run) => number): Line {
  for (const run of runs.toReversed()) {
    const count = Math.min(lastOf(run), countIn(run));
    if (count >= 0) return lineOf(run, count);
  }
  return { beat: 0, bar: 1 };
}
const under = (runs: readonly Run[], beat: number): Line =>
  lastBy(runs, ({ origin, step }) => Math.floor((beat - origin) / step));

/** `beat` か、その手前の、最後の線。 */
export const lineUnder = (lines: Lines, beat: number): number => under(runsOf(lines), beat).beat;
/** `beat` より先の、最初の線。 */
export const lineAfter = (lines: Lines, beat: number): number => next(runsOf(lines), beat).beat;
/** `beat` より手前の、最後の線。`slack` (線の間を 1 として) だけ過ぎた線は、まだ過ぎていないことにする。頭より前は、頭。 */
export const lineBefore = (lines: Lines, beat: number, slack = EDGE): number =>
  lastBy(runsOf(lines), ({ origin, step }) => Math.ceil((beat - origin) / step - slack) - 1).beat;

/** `beat` にいちばん近い線。 */
export function lineNear(lines: Lines, beat: number): number {
  const runs = runsOf(lines);
  const below = under(runs, beat).beat;
  const above = next(runs, below).beat;
  return beat - below < above - beat ? below : above;
}

/** `beat` のところの、線の間 (拍)。 */
export function gapAt(lines: Lines, beat: number): number {
  const runs = runsOf(lines);
  const at = stretches(lines.meter).findLastIndex(({ start }) => start <= beat);
  return runs[Math.max(0, at)]?.step ?? 1;
}

/**
 * 範囲 `seen` を幅 `width` に描くときの線。拡大すれば拍ごと、縮めれば 1・2・4・8… 小節ごと: 見えている拍子のどれでも、
 * {@link NARROWEST} より狭くは並べない (短く終わる小節の、終わりだけは別)。
 */
export function linesIn(seen: Sight, width: number, meter: SongMeter): Lines {
  const all = stretches(meter);
  const signatures = all
    .filter(({ start }, at) => start < seen.end && (all[at + 1]?.start ?? Infinity) > seen.start)
    .map(({ signature }) => signature);
  const least = ((seen.end - seen.start) / Math.max(1, width)) * NARROWEST;
  if (Math.min(...signatures.map((own) => unitOf(own))) >= least) return { meter, bars: null };
  const bar = Math.min(...signatures.map((own) => barOf(own)));
  return { meter, bars: 2 ** Math.max(0, Math.ceil(Math.log2(least / bar))) };
}

/** `from` から `to` の手前までの線。 */
export function linesFrom(lines: Lines, from: number, to: number): Line[] {
  const runs = runsOf(lines);
  const found: Line[] = [];
  const first = under(runs, from);
  let line = first.beat >= from ? first : next(runs, first.beat);
  while (line.beat < to) {
    found.push(line);
    line = next(runs, line.beat);
  }
  return found;
}

/** 線に合わせる手: 近い線、次の線、手前の線。 */
export const alongLines = (lines: Lines) => ({
  near: (beat: number) => lineNear(lines, beat),
  after: (beat: number) => lineAfter(lines, beat),
  before: (beat: number, slack?: number) => lineBefore(lines, beat, slack),
});
