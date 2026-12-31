// 曲の途中の、拍子の変化: 目盛りの上の旗と、下の欄。変化に ID はなく、曲の頭からの拍で指す。DOM に依存しない。
import type { Project, SignatureChange, SongPosition } from "../types";
import type { Alone, Intent, ScreenCommand } from "./action";
import { DRAG_THRESHOLD } from "./clipMoves";
import { lineAfter, lineNear, lineUnder } from "./songLines";
import { linesOf, type Scale } from "./songRuler";
import { changing, meterOf, sameMeter, signatureAtStart, type SongMeter } from "./timed";
import type { Direction } from "./trackCommands";
import { formatPosition, formatSignature, parsePosition, type Denominator } from "./transport";
import { shareAt, type Sight } from "./window";

export type Changes = readonly SignatureChange[];
type Song = Pick<Project, "signatures">;
const NONE: SignatureChange[] = [];
/** 途中の変化。無い曲には、届かない。 */
export const changesOf = ({ signatures = NONE }: Song): Changes => signatures;
/** `at` に置いてある変化。 */
export const changeAt = (project: Song, at: SongPosition): SignatureChange | undefined =>
  changesOf(project).find((one) => one.at === at);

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

/** 欄を開いている変化と、そのとき並んでいた変化。 */
export interface Opened {
  at: number;
  all: Changes;
}

/** 開いている変化を追う: 1 つだけが別の拍へ移ったなら、移った先。消えたか、いくつも動いたなら null。 */
export function followed(open: Opened, now: Changes): Opened | null {
  if (open.all === now) return open;
  if (now.some(({ at }) => at === open.at)) return { at: open.at, all: now };
  const moved = now.filter(({ at }) => open.all.every((one) => one.at !== at));
  const [only] = moved;
  return only !== undefined && moved.length === 1 && now.length === open.all.length ? { at: only.at, all: now } : null;
}

/** 掴んでいる旗。 */
export interface FlagHold {
  x: number;
  from: number;
  /** 離したら移る先。まだ動かしていなければ null。 */
  to: number | null;
  /** 掴んだときの並びと拍子。替わったら、ドラッグは終わる。 */
  all: Changes;
  meter: SongMeter;
}

export const grabFlag = (x: number, from: number, all: Changes, { meter }: Scale): FlagHold => ({
  x,
  from,
  to: null,
  all,
  meter,
});
export const liveFlag = (hold: FlagHold, all: Changes, { meter }: Scale): FlagHold | null =>
  sameChanges(hold.all, all) && sameMeter(hold.meter, meter) ? hold : null;

/** `x` まで引いた。掴んだ変化を除いた曲の線に合わせる: 自分が切った小節には、合わせない。曲の頭へは行かない。 */
export function pullFlag(hold: FlagHold, { x, fine }: { x: number; fine: boolean }, scale: Scale): FlagHold {
  const { from, all, meter } = hold;
  if (hold.to === null && Math.abs(x - hold.x) < DRAG_THRESHOLD) return hold;
  const others = all.filter(({ at }) => at !== from).map(({ at, signature }) => ({ start: at, signature }));
  const lines = linesOf({ ...scale, meter: changing(meter.atStart, others) }, fine);
  const { start, end } = scale.seen;
  const beat = from + ((x - hold.x) / Math.max(1, scale.width)) * (end - start);
  return { ...hold, to: lineNear(lines, beat) || lineAfter(lines, 0) };
}

const movedTo = (all: Changes, from: number, to: number): Changes =>
  all.map((one) => (one.at === from ? { at: to, signature: one.signature } : one)).toSorted((a, b) => a.at - b.at);
/** 引いているあいだの並び。ほかの変化の上では、その旗を隠す (離しても、移らない)。 */
export const pulledFlags = ({ all, from, to }: FlagHold): Changes =>
  to === null
    ? all
    : movedTo(
        all.filter(({ at }) => at === from || at !== to),
        from,
        to,
      );

/** 離した。動かないか、ほかの変化の上なら null。 */
export function dropFlag({ all, from, to }: FlagHold): { to: Changes; action: Alone } | null {
  if (to === null || all.some(({ at }) => at === to)) return null;
  return { to: movedTo(all, from, to), action: { alone: { type: "signature_change_move", from, to } } };
}

/** 目盛りの上の旗。 */
export interface Flag extends SignatureChange {
  /** 描き直しても同じ旗だと言う名前: 引いているあいだは、掴んだときの拍 (替わると、掴んでいる要素が消える)。 */
  key: number;
  left: number;
  /** 番号と拍子を書く幅が次の旗までに無ければ、印だけの幅 (px)。書けるなら null。 */
  thin: number | null;
  /** 始まる小節の番号。 */
  bar: number;
}
/** 番号と拍子を書く幅 (px)。 */
const FLAG_WIDTH = 64;
/** 印だけの旗の幅 (px)。次の旗に重ねない。 */
const THIN = 8;
/** これより狭ければ描かない (px)。押せず、次の旗の下になる: 拡大すれば出る。引いているものだけは、いつも描く。 */
const THINNEST = 3;

/** 見えている旗。`hold` は、引いているもの。 */
export function flagsIn(
  seen: Sight,
  width: number,
  meter: SongMeter,
  changes: Changes,
  hold: FlagHold | null = null,
): Flag[] {
  const { later } = changing(
    meter.atStart,
    changes.map(({ at, signature }) => ({ start: at, signature })),
  );
  const leftOf = (at: number) => shareAt(seen, at) * width;
  return later.flatMap(({ start: at, bar, signature }, index) => {
    const left = leftOf(at);
    const room = leftOf(later[index + 1]?.start ?? Infinity) - left;
    const key = at === hold?.to ? hold.from : at;
    if (at < seen.start || at >= seen.end || (room < THINNEST && key === at)) return [];
    const thin = room < FLAG_WIDTH ? Math.max(THINNEST, Math.min(THIN, room)) : null;
    return [{ key, at, bar, signature, left, thin }];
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
