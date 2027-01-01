// 曲の画面の、トラック 1 行に描くもの。配置は 4,096 個まであるので、見えているものだけを、行に 1 本の線画と、名前の読める幅のものだけの
// 要素にする。DOM に依存しない。
import type { ClipId, PlacementSummary } from "../types";
import { isNoteClip } from "./clips";
import type { Sight } from "./window";

/** これより狭い配置は、1 つずつは見えない: 隣と合わせて、帯にする (px)。 */
export const NARROW = 3;
/** 名前を出す、いちばん狭い幅 (px)。 */
export const NAMED = 24;

/** 配置を描く高さと、行の上の端からの余白 (px)。行の高さ (--song-row-h) から、上下の余白を除いたもの。 */
export const BLOCK_HEIGHT = 20;
export const BLOCK_TOP = 4;

/** 描く区間 (px。左の端が 0)。 */
export interface Stretch {
  x: number;
  width: number;
}

export interface NamedBlock extends Stretch {
  own: PlacementSummary;
  clip: ClipId;
  name: string;
  kind: "notes" | "audio";
  /** 始まりと終わりが見えているか。見えている端だけを、掴める。 */
  opens: boolean;
  closes: boolean;
}

export interface RowDrawing {
  /** 1 つずつの配置。 */
  blocks: Stretch[];
  /** 狭い配置が集まったところ。1 つの長い配置と、見分けの付く描き方をする。 */
  bands: Stretch[];
  named: NamedBlock[];
}

/** 終わりが `beat` よりうしろの、はじめの配置の番号。 */
export function firstAfter(song: readonly PlacementSummary[], beat: number): number {
  let [low, high] = [0, song.length];
  while (low < high) {
    const middle = Math.floor((low + high) / 2);
    if ((song[middle]?.end ?? 0) > beat) high = middle;
    else low = middle + 1;
  }
  return low;
}

/** 始まりの順に並び、重ならない配置 `song` を、範囲 `seen` を幅 `width` に描く形にする。 */
export function drawingOf(song: readonly PlacementSummary[], seen: Sight, width: number): RowDrawing {
  const drawing: RowDrawing = { blocks: [], bands: [], named: [] };
  if (width <= 0) return drawing;
  const scale = width / (seen.end - seen.start);
  for (let at = firstAfter(song, seen.start); at < song.length; at += 1) {
    const own = song[at];
    if (own === undefined || own.start >= seen.end) break;
    const left = Math.max(0, (own.start - seen.start) * scale);
    const right = Math.min(width, (own.end - seen.start) * scale);
    if ((own.end - own.start) * scale < NARROW) {
      const last = drawing.bands.at(-1);
      // すき間が見えないほど近ければ、前の帯の続き。
      if (last !== undefined && left - (last.x + last.width) < NARROW)
        last.width = Math.max(last.width, right - last.x);
      else drawing.bands.push({ x: left, width: Math.max(1, right - left) });
      continue;
    }
    const block = { x: left, width: right - left };
    drawing.blocks.push(block);
    const { clip } = own;
    if (block.width >= NAMED)
      drawing.named.push({
        ...block,
        own,
        clip: clip.id,
        name: clip.name,
        kind: isNoteClip(clip) ? "notes" : "audio",
        opens: own.start >= seen.start,
        closes: own.end <= seen.end,
      });
  }
  return drawing;
}

/** 区間を 1 本の `path` にする。1 px のすき間を右に空ける: 続いている配置の、境が見える。 */
export const pathOf = (stretches: readonly Stretch[], height: number): string =>
  stretches
    .map(
      ({ x, width }) =>
        `M${x.toFixed(1)} 0h${Math.max(1, width - 1).toFixed(1)}v${height}h-${Math.max(1, width - 1).toFixed(1)}z`,
    )
    .join("");

/** 2 つの並びが、同じに描けるか。答えのたびに新しいものが届くので、値で比べる。 */
export function drawsAlike(
  one: readonly PlacementSummary[] | null | undefined,
  other: readonly PlacementSummary[] | null | undefined,
): boolean {
  if (one === other) return true;
  if (!one || !other || one.length !== other.length) return false;
  return one.every((own, at) => {
    const next = other[at];
    return (
      next !== undefined &&
      own.start === next.start &&
      own.end === next.end &&
      own.fade_in === next.fade_in &&
      own.fade_out === next.fade_out &&
      own.clip.id === next.clip.id &&
      own.clip.changed_at === next.clip.changed_at
    );
  });
}

/** トラックごとの並びが、どれも同じに描けるか。 */
export const allDrawAlike = (
  one: readonly (readonly PlacementSummary[] | null)[],
  other: readonly (readonly PlacementSummary[] | null)[],
): boolean => one.length === other.length && one.every((song, at) => drawsAlike(song, other[at]));
