// 曲の目盛りの上の旗: 拍子の変化と、テンポの変化の、どちらにも同じこと。変化に ID はなく、曲の頭からの拍で指す。DOM に依存しない。
import type { Alone, ScreenCommand } from "./action";
import { DRAG_THRESHOLD } from "./clipMoves";
import type { Scale } from "./songRuler";
import { sameMeter, type SongMeter } from "./timed";
import { shareAt, type Sight } from "./window";

/** 曲の途中の変化。並びは、始まる順。 */
export interface Change {
  at: number;
}

/** 欄を開いている変化と、そのとき並んでいた変化。 */
export interface Opened<Own extends Change> {
  at: number;
  all: readonly Own[];
  /** 置いたばかりで開いたか。 */
  added: boolean;
}

/** 開いている変化を追う: 1 つだけが別の拍へ移ったなら、移った先。消えたか、いくつも動いたなら null。 */
export function followed<Own extends Change>(open: Opened<Own>, now: readonly Own[]): Opened<Own> | null {
  if (open.all === now) return open;
  if (now.some(({ at }) => at === open.at)) return { ...open, all: now };
  const moved = now.filter(({ at }) => open.all.every((one) => one.at !== at));
  const [only] = moved;
  return only !== undefined && moved.length === 1 && now.length === open.all.length
    ? { ...open, at: only.at, all: now }
    : null;
}

/** 掴んでいる旗。 */
export interface FlagHold<Own extends Change> {
  x: number;
  from: number;
  /** 離したら移る先。まだ動かしていなければ null。 */
  to: number | null;
  /** 掴んだときの並びと拍子。替わったら、ドラッグは終わる。 */
  all: readonly Own[];
  meter: SongMeter;
}

export const grabFlag = <Own extends Change>(
  x: number,
  from: number,
  all: readonly Own[],
  { meter }: Scale,
): FlagHold<Own> => ({ x, from, to: null, all, meter });

/** 掴んだときの並びと拍子のままか。違えば null。 */
export const liveFlag = <Own extends Change>(
  hold: FlagHold<Own>,
  isSame: boolean,
  { meter }: Scale,
): FlagHold<Own> | null => (isSame && sameMeter(hold.meter, meter) ? hold : null);

/** `x` まで引いた拍。まだ引いたことにならなければ null。 */
export function pulledTo(hold: FlagHold<Change>, x: number, { seen, width }: Scale): number | null {
  if (hold.to === null && Math.abs(x - hold.x) < DRAG_THRESHOLD) return null;
  return hold.from + ((x - hold.x) / Math.max(1, width)) * (seen.end - seen.start);
}

const movedTo = <Own extends Change>(all: readonly Own[], from: number, to: number): readonly Own[] =>
  all.map((one) => (one.at === from ? { ...one, at: to } : one)).toSorted((a, b) => a.at - b.at);
/** 引いているあいだの並び。ほかの変化の上では、その旗を隠す (離しても、移らない)。 */
export const pulledFlags = <Own extends Change>({ all, from, to }: FlagHold<Own>): readonly Own[] =>
  to === null
    ? all
    : movedTo(
        all.filter(({ at }) => at === from || at !== to),
        from,
        to,
      );

/** 離した。動かないか、ほかの変化の上なら null。`command` は、送るもの。 */
export function dropFlag<Own extends Change>(
  { all, from, to }: FlagHold<Own>,
  command: (from: number, to: number) => ScreenCommand,
): { to: readonly Own[]; action: Alone } | null {
  if (to === null || all.some(({ at }) => at === to)) return null;
  return { to: movedTo(all, from, to), action: { alone: command(from, to) } };
}

/** 旗の場所。 */
export interface Spot {
  /** 描き直しても同じ旗だと言う名前: 引いているあいだは、掴んだときの拍 (替わると、掴んでいる要素が消える)。 */
  key: number;
  at: number;
  left: number;
  /** 字を書く幅が次の旗までに無ければ、印だけの幅 (px)。書けるなら null。 */
  thin: number | null;
}
/** 字を書く幅 (px)。 */
const FLAG_WIDTH = 64;
/** 印だけの旗の幅 (px)。次の旗に重ねない。 */
const THIN = 8;
/** これより狭ければ描かない (px)。`.song-flag` の左右の枠 (3 + 1) より細くはならず、次の旗の下になる: 拡大すれば出る。引いているものだけは、いつも描く。 */
const THINNEST = 4;

/** 見えている旗の場所。`hold` は、引いているもの。 */
export function spotsIn<Own extends Change>(
  seen: Sight,
  width: number,
  changes: readonly Own[],
  hold: FlagHold<Own> | null = null,
): (Spot & { own: Own })[] {
  const leftOf = (at: number) => shareAt(seen, at) * width;
  return changes.flatMap((own, index) => {
    const { at } = own;
    const left = leftOf(at);
    const room = leftOf(changes[index + 1]?.at ?? Infinity) - left;
    const key = at === hold?.to ? hold.from : at;
    if (at < seen.start || at >= seen.end || (room < THINNEST && key === at)) return [];
    const thin = room < FLAG_WIDTH ? Math.max(THINNEST, Math.min(THIN, room)) : null;
    return [{ key, at, left, thin, own }];
  });
}
