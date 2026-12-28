// ワープのマーカーをポインターで動かす。拍はそのままで、音の中の場所だけが替わる。動かしているあいだは画面だけを変え、離したときに
// Command を 1 つだけ送る。DOM に依存しない。
import type { WarpMarker } from "../types";
import type { Intent } from "./action";
import type { SoundClip } from "./clips";
import { beatText } from "./laneDrawing";
import { DRAG_THRESHOLD } from "./rollMath";
import { sameMarker, sameMarkers } from "./markerTrail";
import { placeMarker } from "./warpCommands";
import { placeText, reachIn, type MarkerRow, type StripBox } from "./warpMarkers";
import { kept, markerRoom, nearHit } from "./warpRoom";

export interface MarkerDrag {
  /** 掴んだときの帯。マーカーか音が変わったら、ドラッグは終わる。 */
  seen: MarkerRow;
  /** 掴んだマーカーの番号 (0 始まり) と、掴んだときの姿。 */
  index: number;
  from: WarpMarker;
  /** 掴んだところ (画面の px) と、そのときの帯の場所。 */
  x: number;
  strip: StripBox;
  moved: boolean;
  to: WarpMarker;
  /** `to` を決めた、ポインターの場所と、⌘ を押していたか。同じなら、あとから打音の頭が届いても、決め直さない。 */
  aim: { x: number; free: boolean };
  /** 打音の頭に合わせてあるか。 */
  onHit: boolean;
}

/** マーカーを掴む。並びに無ければ null。 */
export function grabMarker(row: MarkerRow, from: WarpMarker, x: number, strip: StripBox): MarkerDrag | null {
  const index = row.markers.findIndex((marker) => sameMarker(marker, from));
  return index === -1
    ? null
    : { seen: row, index, from, x, strip, moved: false, to: from, aim: { x, free: false }, onHit: false };
}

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
 *
 * 帯の場所か幅が、掴んだときと違えば null: 同じポインターの位置が、見せていたのとは別の場所になるので、ドラッグをやめる。
 */
export function dragMarker(
  drag: MarkerDrag,
  row: MarkerRow,
  x: number,
  strip: StripBox,
  free: boolean,
): MarkerDrag | null {
  if (strip.x !== drag.strip.x || strip.width !== drag.strip.width) return null;
  const { seen, index, from } = drag;
  if (drag.moved && x === drag.aim.x && free === drag.aim.free) return drag;
  const moved = drag.moved || Math.abs(x - drag.x) >= DRAG_THRESHOLD;
  const room = markerRoom(seen.markers, index, seen.source);
  if (!moved || room === null || strip.width <= 0) return drag;
  const frame = kept(from.frame + Math.round(((x - drag.x) / strip.width) * (seen.seen.end - seen.seen.start)), room);
  const hit = free ? null : nearHit(row.hits, frame, reachIn(row, strip), room);
  return { ...drag, moved, aim: { x, free }, to: { ...from, frame: hit ?? frame }, onHit: hit !== null };
}

/** 離したところへ動かす。動いていなければ null。 */
export const dropMarker = ({ seen, index, from, to }: MarkerDrag): Intent | null =>
  sameMarker(from, to) ? null : placeMarker(seen.at, seen.markers, index, to);

/** 動かしている途中の並び。 */
export const draggedMarkers = ({ seen, index, to }: MarkerDrag): readonly WarpMarker[] => seen.markers.with(index, to);

/** そのマーカーのときの、クリップ。波形の上のもの (拍の線、フェード、切れるところ) を、途中の姿で描く。 */
export const clipWith = (clip: SoundClip, markers: readonly WarpMarker[]): SoundClip =>
  clip.audio.warp ? { ...clip, audio: { ...clip.audio, warp: { ...clip.audio.warp, markers: [...markers] } } } : clip;

/** 動かしているあいだの読み。替わるのは、その拍が来る、音の場所。 */
export const dragReading = ({ seen, to, onHit }: MarkerDrag): string =>
  `${beatText(to.beat)}を ${placeText(to, seen.source)} に${onHit ? " (打音の頭)" : ""} · 離すと確定`;
