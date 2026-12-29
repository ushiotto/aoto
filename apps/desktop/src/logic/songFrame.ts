// 曲の画面の、空いたところからの囲み。触れた配置を選ぶ。DOM に依存しない。
import type { Project, Track } from "../types";
import { DRAG_THRESHOLD } from "./clipMoves";
import type { Placed } from "./slots";
import { chose, framedIn, type Chose } from "./songChoice";
import { beatAt, type Scale } from "./songRuler";
import { SONG_ROW, songTracks } from "./songSight";
import { shareAt } from "./window";

/** 位置: 横は、見えている範囲の左の端から (px)。縦は、1 行めの上の端から (px)。 */
interface Point {
  x: number;
  y: number;
}
/** 途中の囲み。 */
export interface SongFrame {
  /** 始めたところ。横は拍で持つ。 */
  from: { beat: number; y: number };
  at: Point;
  to: Point;
  /** 囲んだものを足す、もとの選択 (⇧ か ⌘)。無ければ、選び直す。 */
  base: readonly Placed[];
  adds: boolean;
  /** しきい値を超えて動いたか (超えなければ、選ぶのをやめる)。 */
  moved: boolean;
  tracks: readonly Track[];
  scale: Scale;
}

export const startSongFrame = (
  at: Point,
  scale: Scale,
  tracks: readonly Track[],
  { base, adds }: Pick<SongFrame, "base" | "adds">,
): SongFrame => ({
  from: { beat: beatAt(at.x, scale), y: at.y },
  at,
  to: at,
  base: adds ? base : [],
  adds,
  moved: false,
  tracks,
  scale,
});

export function pullSongFrame(frame: SongFrame, to: Point): SongFrame {
  const moved = frame.moved || Math.hypot(to.x - frame.at.x, to.y - frame.at.y) >= DRAG_THRESHOLD;
  return moved ? { ...frame, to, moved } : frame;
}

/** 囲みが、まだ同じ絵の上にあるか。違えば null: 同じポインターの位置が、別の配置を指す。 */
export const liveSongFrame = (frame: SongFrame, tracks: readonly Track[], { seen, width }: Scale): SongFrame | null => {
  const { scale } = frame;
  const isSame = scale.width === width && scale.seen.start === seen.start && scale.seen.end === seen.end;
  return isSame && frame.tracks.length === tracks.length && frame.tracks.every(({ id }, at) => id === tracks[at]?.id)
    ? frame
    : null;
};

/** 囲みに触れた配置と、足すなら、もとの選択。 */
export function framedSong(project: Project, { from, to, base, scale }: SongFrame): Chose {
  const [start = 0, end = 0] = [from.beat, beatAt(to.x, scale)].toSorted((a, b) => a - b);
  const last = songTracks(project).length - 1;
  const [first = 0, until = 0] = [from.y, to.y]
    .map((y) => Math.max(0, Math.min(last, Math.floor(y / SONG_ROW))))
    .toSorted((a, b) => a - b);
  const touched = framedIn(project, { rows: { from: first, to: until }, start, end });
  const known = new Set(base.map(({ clip }) => clip));
  return chose([...base, ...touched.filter(({ clip }) => !known.has(clip))], base[0] ?? null);
}

/** 囲みの置き場所 (行の並ぶところの中で)。上に目盛りの 1 行がある。 */
export function songFrameBox({ from, to, scale }: SongFrame, rows: number) {
  const x = Math.max(0, Math.min(1, shareAt(scale.seen, from.beat))) * scale.width;
  const across = Math.max(0, Math.min(scale.width, to.x));
  const [low, high] = [0, rows * SONG_ROW];
  const [top = 0, bottom = 0] = [from.y, to.y].map((y) => Math.max(low, Math.min(high, y))).toSorted((a, b) => a - b);
  return {
    left: `calc(var(--song-head-w) + ${Math.min(x, across)}px)`,
    width: Math.abs(across - x),
    top: top + SONG_ROW,
    height: bottom - top,
  };
}
