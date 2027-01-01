// 曲の途中の、拍子の変化: 目盛りの上の旗と、下の欄。変化に ID はなく、曲の頭からの拍で指す。DOM に依存しない。
import type { Project, SignatureChange, SongPosition, TimeSignature } from "../types";
import type { Intent, ScreenCommand } from "./action";
import { dropFlag, pulledTo, spotsIn, type FlagHold, type Spot } from "./rulerFlags";
import { lineAfter, lineNear, lineUnder } from "./songLines";
import { linesOf, type Scale } from "./songRuler";
import { changing, meterOf, signatureAtStart, type SongMeter } from "./timed";
import type { Direction } from "./trackCommands";
import { formatPosition, formatSignature, parsePosition, type Denominator } from "./transport";
import type { Sight } from "./window";

export type Changes = readonly SignatureChange[];
type Song = Pick<Project, "signatures">;
const NONE: SignatureChange[] = [];
/** 途中の変化。無い曲には、届かない。 */
export const changesOf = ({ signatures = NONE }: Song): Changes => signatures;
/** `at` に置いてある変化。 */
export const changeAt = (project: Song, at: SongPosition): SignatureChange | undefined =>
  changesOf(project).find((one) => one.at === at);

const stretchOf = ({ at, signature }: SignatureChange) => ({ start: at, signature });

const sameChange = (a: SignatureChange | undefined, b: SignatureChange | undefined): boolean =>
  a?.at === b?.at &&
  a?.signature.numerator === b?.signature.numerator &&
  a?.signature.denominator === b?.signature.denominator;
export const sameChanges = (a: Changes, b: Changes): boolean =>
  a === b || (a.length === b.length && a.every((one, at) => sameChange(one, b[at])));
/** `at` にある変化 (無いことも) が、どちらの中身でも同じか。 */
export const sameChangeAt = (seen: Song, now: Song, at: SongPosition): boolean =>
  sameChange(changeAt(seen, at), changeAt(now, at));

/** 拍 `beats` のある小節の頭。最初の小節なら、2 小節めの頭: 曲の頭の拍子は、変化ではない。 */
export function placeToAdd(meter: SongMeter, beats: number): number {
  const bars = { meter, bars: 1 };
  return lineUnder(bars, beats) || lineAfter(bars, 0);
}

/** `at` に、そこでいま続いている拍子の変化を置く (数は、置いてから変える)。もうあれば null。 */
export const addChange =
  (at: number): Intent =>
  (project) => {
    if (changeAt(project, at) !== undefined) return null;
    const { numerator, denominator } =
      changesOf(project).findLast((one) => one.at < at)?.signature ?? signatureAtStart(project);
    return { type: "signature_change_set", at, numerator, denominator };
  };

/** `at` の変化の分子を 1 動かす (範囲の外は、アプリが断る)。 */
export const stepChange =
  (at: number, direction: Direction): Intent =>
  (project) => {
    const own = changeAt(project, at)?.signature;
    return own ? { type: "signature_change_set", at, ...own, numerator: own.numerator + direction } : null;
  };

/** `at` の変化の分母を選ぶ。 */
export const setChangeDenominator =
  (at: number, denominator: Denominator): Intent =>
  (project) => {
    const own = changeAt(project, at)?.signature;
    return own ? { type: "signature_change_set", at, ...own, denominator: Number(denominator) } : null;
  };

export const removeChange = (at: number): ScreenCommand => ({ type: "signature_change_remove", at });

/** `from` の変化を、書いた位置へ移す。読めないか、動かないなら null。小節:拍 で書いた位置は、アプリが拍に直す。 */
export function moveChange(from: number, text: string): ScreenCommand | null {
  const to = parsePosition(text);
  return to === null || to === from ? null : { type: "signature_change_move", from, to };
}

/** 掴んでいる、拍子の旗。 */
export type SignatureHold = FlagHold<SignatureChange>;

/** `x` まで引いた。掴んだ変化を除いた曲の線に合わせる: 自分が切った小節には、合わせない。曲の頭へは行かない。 */
export function pullFlag(hold: SignatureHold, { x, fine }: { x: number; fine: boolean }, scale: Scale): SignatureHold {
  const beat = pulledTo(hold, x, scale);
  if (beat === null) return hold;
  const others = hold.all.filter(({ at }) => at !== hold.from);
  const lines = linesOf(
    {
      ...scale,
      meter: changing(
        hold.meter.atStart,
        others.map((own) => stretchOf(own)),
      ),
    },
    fine,
  );
  return { ...hold, to: lineNear(lines, beat) || lineAfter(lines, 0) };
}

/** 離した。 */
export const dropSignature = (hold: SignatureHold) =>
  dropFlag(hold, (from, to) => ({ type: "signature_change_move", from, to }));

/** 目盛りの上の旗。 */
export interface Flag extends Spot {
  signature: TimeSignature;
  /** 始まる小節の番号。 */
  bar: number;
}

/** 見えている旗。`hold` は、引いているもの。 */
export function flagsIn(
  seen: Sight,
  width: number,
  meter: SongMeter,
  changes: Changes,
  hold: SignatureHold | null = null,
): Flag[] {
  const { later } = changing(
    meter.atStart,
    changes.map((own) => stretchOf(own)),
  );
  return spotsIn(seen, width, changes, hold).map((spot) => {
    const { at, signature } = spot.own;
    return Object.assign(spot, { signature, bar: later.find(({ start }) => start === at)?.bar ?? 1 });
  });
}

/** 下の欄に出す、変化の場所: 始まる小節の番号、位置、その読み方を決めるもの。 */
export function placeOf(project: Project, { at, signature }: SignatureChange) {
  const meter = meterOf(project);
  return {
    bar: meter.later.find(({ start }) => start === at)?.bar ?? 1,
    text: formatPosition(at, meter),
    on: `${at} ${formatSignature(signature)}`,
  };
}
