// ワープのマーカーをポインターで動かす。拍はそのままで、音の中の場所だけが替わる。動かしているあいだは画面だけを変え、離したときに
// Command を 1 つだけ送る。DOM に依存しない。
import type { WarpMarker } from "../types";
import type { SoundClip } from "./clips";
import { beatText } from "./laneDrawing";
import { DRAG_THRESHOLD } from "./rollMath";
import { sameMarker } from "./warpCommands";
import { placeText, reachIn, type MarkerRow, type StripBox } from "./warpMarkers";
import { kept, markerRoom, nearHit } from "./warpRoom";

export interface MarkerDrag {
  /** 掴んだときの帯。マーカーか音が変わったら、ドラッグは終わる。 */
  seen: MarkerRow;
  /** 掴んだマーカーの番号 (0 始まり) と、掴んだときの姿。 */
  index: number;
  from: WarpMarker;
  /** 掴んだところ (画面の px)。 */
  x: number;
  moved: boolean;
  to: WarpMarker;
  /** 打音の頭に合わせてあるか。 */
  onHit: boolean;
}

/** マーカーを掴む。並びに無ければ null。 */
export function grabMarker(row: MarkerRow, from: WarpMarker, x: number): MarkerDrag | null {
  const index = row.markers.findIndex((marker) => sameMarker(marker, from));
  return index === -1 ? null : { seen: row, index, from, x, moved: false, to: from, onHit: false };
}

const sameMarkers = (a: readonly WarpMarker[], b: readonly WarpMarker[]) =>
  a === b ||
  (a.length === b.length &&
    a.every((marker, index) => {
      const other = b[index];
      return other !== undefined && sameMarker(marker, other);
    }));

/** 続けられるか: 同じクリップの同じ音で、どのマーカーも、掴んだときのまま。 */
export const liveMarkerDrag = (drag: MarkerDrag, row: MarkerRow | null): MarkerDrag | null =>
  row !== null &&
  row.at.clip === drag.seen.at.clip &&
  row.at.sound === drag.seen.at.sound &&
  sameMarkers(row.markers, drag.seen.markers)
    ? drag
    : null;

/**
 * `x` まで動かした。隣は越えず、もとのテンポの範囲も出ない。打音の頭が近ければ、そこに合わせる (`free` なら、合わせない)。少し動くまでは、
 * 動かさない (選ぶだけの押しで、音を変えない)。頭は、いまの帯 `row` のもの: 掴んだあとに、読み終わることがある。
 */
export function dragMarker(drag: MarkerDrag, row: MarkerRow, x: number, strip: StripBox, free: boolean): MarkerDrag {
  const { seen, index, from } = drag;
  const moved = drag.moved || Math.abs(x - drag.x) >= DRAG_THRESHOLD;
  const room = markerRoom(seen.markers, index, seen.source);
  if (!moved || room === null || strip.width <= 0) return drag;
  const frame = kept(from.frame + Math.round(((x - drag.x) / strip.width) * seen.source.frames), room);
  const hit = free ? null : nearHit(row.hits, frame, reachIn(row, strip), room);
  return { ...drag, moved, to: { ...from, frame: hit ?? frame }, onHit: hit !== null };
}

/** 動かしている途中の並び。 */
export const draggedMarkers = ({ seen, index, to }: MarkerDrag): readonly WarpMarker[] => seen.markers.with(index, to);

/** そのマーカーのときの、クリップ。波形の上のもの (拍の線、フェード、切れるところ) を、途中の姿で描く。 */
export const clipWith = (clip: SoundClip, markers: readonly WarpMarker[]): SoundClip =>
  clip.audio.warp ? { ...clip, audio: { ...clip.audio, warp: { ...clip.audio.warp, markers: [...markers] } } } : clip;

/** 動かしているあいだの読み。替わるのは、その拍が来る、音の場所。 */
export const dragReading = ({ seen, to, onHit }: MarkerDrag): string =>
  `${beatText(to.beat)}を ${placeText(to, seen.source)} に${onHit ? " (打音の頭)" : ""} · 離すと確定`;
