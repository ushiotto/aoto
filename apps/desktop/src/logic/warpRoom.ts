// ワープのマーカーを、拍を変えずに動かせる範囲と、その中の打音の頭。DOM に依存しない。
//
// 決めるのは Rust (`aoto_core::WarpMarkers`) で、コマンドが通る範囲の表 (src/bindings/WARP_ROOMS.ts) と warpRoom.test.ts が突き合わせる。
// ずれたら、こちらを直す。
import { WARP_TEMPOS } from "../parameters";
import type { AssetSource, WarpMarker } from "../types";
import type { Direction } from "./trackCommands";

/** 動かせる、いちばん手前と奥のフレーム。 */
export type Room = readonly [low: number, high: number];

/** `beats` 拍のあいだに入れるフレーム数の、いちばん少ない数と多い数: もとのテンポが、範囲に入るように。 */
function gap(beats: number, { sample_rate: rate }: AssetSource): Room {
  const [slowest, fastest] = WARP_TEMPOS;
  const frames = beats * 60 * rate;
  return [Math.ceil(frames / fastest), Math.floor(frames / slowest)];
}

/**
 * もとのテンポが範囲の外の区間の、頭のマーカーの番号 (0 始まり)。無ければ -1。レートの違う音に差し替えると、起きる。`moving` を動かす
 * なら、その両どなりは、動かして直せるので数えない。
 */
export const brokenGap = (markers: readonly WarpMarker[], source: AssetSource, moving = -1): number =>
  markers.findIndex((from, index) => {
    const next = markers[index + 1];
    if (next === undefined || index === moving || index + 1 === moving) return false;
    const [least, most] = gap(next.beat - from.beat, source);
    return next.frame - from.frame < least || next.frame - from.frame > most;
  });

/** `markers` の `index` (0 始まり) を、隣を越えずに動かせる範囲。隣が動くまで動かせない・ほかの区間が範囲の外なら null (並びごと断られる)。 */
export function markerRoom(markers: readonly WarpMarker[], index: number, source: AssetSource): Room | null {
  const [own, before, after] = [markers[index], markers[index - 1], markers[index + 1]];
  if (!own || brokenGap(markers, source, index) !== -1) return null;
  let [low, high] = [0, source.frames];
  if (before) {
    const [least, most] = gap(own.beat - before.beat, source);
    [low, high] = [Math.max(low, before.frame + least), Math.min(high, before.frame + most)];
  }
  if (after) {
    const [least, most] = gap(after.beat - own.beat, source);
    [low, high] = [Math.max(low, after.frame - most), Math.min(high, after.frame - least)];
  }
  return low <= high ? [low, high] : null;
}

export const kept = (frame: number, [low, high]: Room): number => Math.max(low, Math.min(high, frame));

/** `frame` にいちばん近い、`room` の中の頭。`reach` フレームより遠ければ null。 */
export function nearHit(hits: readonly number[], frame: number, reach: number, [low, high]: Room): number | null {
  let best: number | null = null;
  for (const hit of hits) {
    const away = Math.abs(hit - frame);
    if (hit >= low && hit <= high && away <= reach && away < Math.abs((best ?? Infinity) - frame)) best = hit;
  }
  return best;
}

/** `frame` より先 (手前) の、次の頭。`room` の外なら null。`hits` に抜けがないところで使うこと (`Heads` の `known`)。 */
export function nextHit(hits: readonly number[], frame: number, direction: Direction, room: Room): number | null {
  const next = direction === 1 ? hits.find((hit) => hit > frame) : hits.findLast((hit) => hit < frame);
  return next !== undefined && kept(next, room) === next ? next : null;
}
