// 曲の目盛りの上でできること: 押せば再生位置を移し、横に動かせばループの範囲を決める。位置は、描いてある線に合わせる。DOM に依存しない。
import type { Project, TimeSignature } from "../types";
import type { Alone, ScreenCommand } from "./action";
import { DRAG_THRESHOLD } from "./clipMoves";
import { markStep } from "./songSight";
import { placeAt, shareAt, type Sight } from "./window";

/** ループの端を掴める、端からの近さ (px)。 */
const GRAB = 5;

/** 目盛りの描き方: 見ている範囲、その幅 (px)、拍子。 */
export interface Scale {
  seen: Sight;
  width: number;
  signature: TimeSignature;
}

export type LoopSpan = Pick<Project["transport"]["loop"], "start" | "end">;
export const sameRange = (a: LoopSpan, b: LoopSpan): boolean => a.start === b.start && a.end === b.end;

/** 目盛りを押しているところ。位置は拍で持つ: 途中で拡大やスクロールをしても、始まりは動かない。 */
export interface RulerHold {
  x: number;
  from: number;
  /** いまの拍。まだ動かしたことになっていなければ null (離せば、そこへ頭出し)。 */
  to: number | null;
  /** 掴んだ、ループの端。端でないところなら null (新しい範囲を引く)。 */
  end: "start" | "end" | null;
  /** 押したときの範囲と拍子。替わったら、ドラッグは終わる。 */
  loop: LoopSpan;
  signature: TimeSignature;
  /** ⌘ を押しているか: 描いてある線ではなく、拍に合わせる。 */
  fine: boolean;
}

/** `x` (px) の拍。端より外は、端。 */
export const beatAt = (x: number, { seen, width }: Scale): number =>
  placeAt(seen, Math.max(0, Math.min(1, x / Math.max(1, width))));
export const lineNear = (beat: number, step: number): number => Math.max(0, Math.round(beat / step) * step);
/** 線の間。`fine` なら、いつも 1 拍。 */
export const stepOf = ({ seen, width, signature }: Scale, fine: boolean): number =>
  fine ? 4 / signature.denominator : markStep(seen, width, signature);

/** `x` (px) を押した。 */
export function pressRuler(x: number, scale: Scale, loop: LoopSpan): RulerHold {
  const away = (beat: number) => Math.abs(shareAt(scale.seen, beat) * scale.width - x);
  const near = away(loop.end) <= away(loop.start) ? "end" : "start";
  const end = away(loop[near]) <= GRAB ? near : null;
  const { start, end: until } = loop;
  return {
    x,
    from: beatAt(x, scale),
    to: null,
    end,
    loop: { start, end: until },
    signature: scale.signature,
    fine: false,
  };
}

/** 範囲か拍子が、ほかから変わったら null: 見せていたものと、違う意味になる。 */
export const liveRuler = (
  hold: RulerHold,
  loop: LoopSpan,
  { numerator, denominator }: TimeSignature,
): RulerHold | null =>
  sameRange(hold.loop, loop) && hold.signature.numerator === numerator && hold.signature.denominator === denominator
    ? hold
    : null;

/** `x` まで動かした。少しだけなら、まだ押しただけ。 */
export const pullRuler = (hold: RulerHold, { x, fine }: { x: number; fine: boolean }, scale: Scale): RulerHold => ({
  ...hold,
  fine,
  to: hold.to === null && Math.abs(x - hold.x) < DRAG_THRESHOLD ? null : beatAt(x, scale),
});

/** いま離したら決まる範囲。動かしていなければ null。線 1 つぶんより短くはならない。 */
export function pulledRange({ from, to, end, loop, fine }: RulerHold, scale: Scale): LoopSpan | null {
  if (to === null) return null;
  const step = stepOf(scale, fine);
  const line = lineNear(to, step);
  if (end === "end") return { start: loop.start, end: Math.max(line, (Math.floor(loop.start / step) + 1) * step) };
  if (end === "start") return { start: Math.min(line, (Math.ceil(loop.end / step) - 1) * step), end: loop.end };
  const start = lineNear(from, step);
  if (line !== start) return { start: Math.min(start, line), end: Math.max(start, line) };
  return to < from && start > 0 ? { start: start - step, end: start } : { start, end: start + step };
}

/** 再生位置を、拍 `position` へ移す。 */
export const seekTo = (position: number): ScreenCommand => ({ type: "transport_seek", position });

/** 押したところに、いちばん近い線。 */
export const pressedLine = ({ from, fine }: RulerHold, scale: Scale): number => lineNear(from, stepOf(scale, fine));

/** 引いた範囲をループにする。端を掴んでいたら、もう片方は、送るときのまま。ループを入れはしない。 */
export const setLoop = ({ start, end }: LoopSpan, moved: RulerHold["end"]): Alone => ({
  alone: ({ transport: { loop } }: Project) => {
    const range = { start: moved === "end" ? loop.start : start, end: moved === "start" ? loop.end : end };
    return range.start < range.end ? { type: "loop_set", ...range } : null;
  },
});

/**
 * 拍 `beats` の、前 (-1) か次 (1) の線。鳴っているあいだは、線を過ぎてすぐなら、その前の線へ戻る: でないと、続けて押しても、
 * 同じ線から離れられない。曲の終わり `whole` より先は画面に無いので、そこで止まる。もう終わりか、その先にいれば、次は null。
 */
export function lineBeside(
  { beats, rolling }: { beats: number; rolling: boolean },
  direction: 1 | -1,
  scale: Scale,
  whole: number,
): number | null {
  const step = stepOf(scale, false);
  const place = beats / step;
  // 2 進の小数の誤差で、いまいる線を「次」と数えない。
  if (direction === 1) return beats < whole ? Math.min(whole, (Math.floor(place + 1e-6) + 1) * step) : null;
  return Math.max(0, Math.min(whole, (Math.ceil(place - (rolling ? 0.25 : 1e-6)) - 1) * step));
}
