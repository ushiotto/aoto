// 再生位置の進め方。アプリは、答えるたびに位置を 1 つ添えるだけ (View.playhead)。そのあいだは、画面が、
// 受け取った位置と時刻から、テンポとループの範囲で先を求める。DOM にも時計にも依存しない。
import type { Playhead, PlayheadChange, Project, View } from "../types";

/** ある時点で受け取った再生位置と、そこから先を求めるのに要るもの。 */
export interface Anchor {
  playhead: Playhead;
  /** 受け取った時刻 (画面の時計。ミリ秒)。 */
  receivedMs: number;
  tempo: number;
  loop: Project["transport"]["loop"];
}

/** ある時刻の再生位置。 */
export interface Moment {
  /** 曲の頭からの拍。 */
  beats: number;
  /** カウントインを数えているか。 */
  countingIn: boolean;
}

/**
 * 訂正 `change` (音声スレッドに変更が当たったあとの位置) を当てた表示。同じ文書の同じ状態のもので、表示の位置より前に
 * 読んだものでなければ当てる。答えと訂正は、どちらが先に届くとも限らない。
 */
export function corrected(view: View, change: PlayheadChange | null): View {
  if (change === null || change.document !== view.document || change.sequence !== view.sequence) return view;
  if ((change.playhead.at_ms ?? 0) < (view.playhead.at_ms ?? 0)) return view;
  return { ...view, playhead: change.playhead };
}

/** 位置が、時間とともに動くか: 音声スレッドが書いた位置 (時刻つき) で、曲が動いているか、カウントインを数えている。 */
export function moves(playhead: Playhead): boolean {
  return playhead.at_ms !== undefined && (playhead.rolling || playhead.count_in_left !== undefined);
}

/**
 * 時刻 `nowMs` での再生位置。
 *
 * - 動かない位置 ({@link moves} でない) は、そのまま。
 * - カウントインを数えているあいだは、位置は動かない。残りを数え終わったところから、曲が動く。
 * - ループが入っていて、受け取った位置が終わりより手前なら、終わりで始まりへ折り返す (終わりは範囲の外)。
 *   終わりより後ろにいる位置は、折り返さない (エンジンと同じ)。
 */
export function positionAt(anchor: Anchor, nowMs: number): Moment {
  const { playhead, loop } = anchor;
  if (!moves(playhead)) return { beats: playhead.beats, countingIn: false };
  const elapsed = (Math.max(0, nowMs - anchor.receivedMs) / 60_000) * anchor.tempo;
  const waiting = playhead.count_in_left ?? 0;
  if (elapsed < waiting) return { beats: playhead.beats, countingIn: true };
  const beats = playhead.beats + (elapsed - waiting);
  const length = loop.end - loop.start;
  if (!loop.enabled || length <= 0 || playhead.beats >= loop.end || beats < loop.end) {
    return { beats, countingIn: false };
  }
  return { beats: loop.start + ((beats - loop.end) % length), countingIn: false };
}
