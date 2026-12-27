// ワープのマーカーの帯: どこに描き、どれを選んでいて、押すと何が起きるか。DOM に依存しない。
import type { AssetSource, AudioClip, WarpMarker } from "../types";
import { beatText } from "./laneDrawing";
import { secondsOf, secondsText } from "./sampler";
import { sameMarker, type WarpAt } from "./warpCommands";

/** 帯に出すもの。ワープを入れてあるクリップにだけ、ある。 */
export interface MarkerRow {
  at: WarpAt;
  source: AssetSource;
  markers: readonly WarpMarker[];
}

export const markerRow = (at: WarpAt, source: AssetSource, { warp }: AudioClip): MarkerRow | null =>
  warp?.enabled === true ? { at, source, markers: warp.markers } : null;

/** 選んでいるマーカー。並びの番号ではなく、マーカーそのものを覚える。 */
export interface MarkerChoice {
  clip: number;
  sound: string | null;
  frame: number;
  /** 足しているところで、まだ届いていなければ null。 */
  beat: number | null;
  /** 自分で動かしているところ: 届けば、このフレームと拍になる。 */
  next?: WarpMarker;
}

export const chosenMarker = ({ at }: MarkerRow, { frame, beat }: WarpMarker): MarkerChoice => ({
  clip: at.clip,
  sound: at.sound,
  frame,
  beat,
});
/** `frame` に足して、届くのを待つ。 */
export const awaited = ({ at }: MarkerRow, frame: number): MarkerChoice => ({
  clip: at.clip,
  sound: at.sound,
  frame,
  beat: null,
});

/** 選んだものを `next` に動かして、届くのを待つ。 */
export const moving = (choice: MarkerChoice, next: WarpMarker): MarkerChoice => ({ ...choice, next });

/** ファイルの中にあるマーカー。短いファイルに差し替えると、うしろが、はみ出す。見えないものは、選べない。 */
const shownMarkers = ({ markers, source }: MarkerRow): readonly WarpMarker[] =>
  markers.filter(({ frame }) => frame <= source.frames);

/**
 * 続けて選んでいられるか。確かに同じマーカーのときだけ: フレームも拍も同じか、自分の操作 (足した・動かした) の結果が届いた。片方だけが
 * 同じものは、選ばない: 消えて、残りの拍が 2 倍になったのかもしれず、そのまま消すと、別のマーカーが消える。
 */
export function liveMarker(held: MarkerChoice, row: MarkerRow | null): MarkerChoice | null {
  if (row === null || held.clip !== row.at.clip || held.sound !== row.at.sound) return null;
  const { frame, beat, next } = held;
  const shown = shownMarkers(row);
  if (beat === null) {
    const added = shown.find((marker) => marker.frame === frame);
    return added === undefined ? held : chosenMarker(row, added);
  }
  if (shown.some((marker) => sameMarker(marker, { frame, beat }))) return held;
  return next !== undefined && shown.some((marker) => sameMarker(marker, next)) ? chosenMarker(row, next) : null;
}

/** 選んでいるマーカーと、その番号 (0 始まり)。 */
export function pickedMarker(choice: MarkerChoice | null, row: MarkerRow | null) {
  const { frame, beat } = choice ?? { frame: 0, beat: null };
  if (row === null || beat === null) return null;
  const shown = shownMarkers(row);
  const index = shown.findIndex((marker) => sameMarker(marker, { frame, beat }));
  const marker = shown[index];
  return marker === undefined ? null : { index, marker };
}

/** 隣のマーカー。何も選んでいなければ、進む向きの、端のもの。 */
export function neighbourMarker(choice: MarkerChoice | null, row: MarkerRow | null, step: 1 | -1): MarkerChoice | null {
  if (row === null) return null;
  const shown = shownMarkers(row);
  const last = shown.length - 1;
  const index = pickedMarker(choice, row)?.index;
  const start = step === 1 ? -1 : last + 1;
  const next = shown[Math.max(0, Math.min(last, (index ?? start) + step))];
  return next === undefined ? choice : chosenMarker(row, next);
}

/** ボタンで足すところ: 選んだマーカー (なければ、最初の) と次のあいだの真ん中。隙間がなければ null。 */
export function freeFrame(row: MarkerRow, index: number | null): number | null {
  const at = Math.min(index ?? 0, row.markers.length - 2);
  const [from, to] = [row.markers[at], row.markers[at + 1]];
  if (!from || !to) return null;
  const middle = Math.round((from.frame + Math.min(to.frame, row.source.frames)) / 2);
  return middle > from.frame && middle < to.frame ? middle : null;
}

/** 帯の、画面での位置と幅。 */
export interface StripBox {
  x: number;
  width: number;
}
/** マーカーを掴める近さ (px)。 */
const REACH = 6;

/** 帯の `x` を押した: 近くのマーカーか、足すフレーム。 */
export function pressStrip(
  row: MarkerRow,
  x: number,
  strip: StripBox,
): { marker: WarpMarker } | { frame: number } | null {
  if (strip.width <= 0) return null;
  const { frames } = row.source;
  const px = (frame: number) => strip.x + (frame / frames) * strip.width;
  const near = shownMarkers(row)
    .map((marker) => ({ marker, away: Math.abs(px(marker.frame) - x) }))
    .filter(({ away }) => away <= REACH)
    .toSorted((a, b) => a.away - b.away)[0];
  if (near) return { marker: near.marker };
  return { frame: Math.max(0, Math.min(frames, Math.round(((x - strip.x) / strip.width) * frames))) };
}

/** 帯の絵: ファイルの中のマーカーの旗。座標は、幅 1000・高さ 10。 */
export const flagsPath = (row: MarkerRow): string =>
  shownMarkers(row)
    .map(({ frame }) => `M${((frame / row.source.frames) * 1000).toFixed(2)} 0v10`)
    .join("");

/** 要素にするマーカーの数の上限 (1,024 個まであるので)。 */
const MARKS = 64;

/** 読み上げる・目立たせるマーカー: 選んだもののまわり。 */
export function markerMarks(row: MarkerRow, index: number | null) {
  const shown = shownMarkers(row);
  const start = Math.max(0, Math.min(shown.length - MARKS, (index ?? 0) - MARKS / 2));
  return shown.slice(start, start + MARKS).map((marker, at) => ({
    number: start + at + 1,
    chosen: start + at === index,
    left: `${(marker.frame / row.source.frames) * 100}%`,
    label: `${beatText(marker.beat)}、${placeText(marker, row.source)}`,
  }));
}

const placeText = ({ frame }: WarpMarker, source: AssetSource) => secondsText(secondsOf({ ...source, frames: frame }));

/** 帯の読み: 選んだマーカーか、数。 */
export function markerReading(row: MarkerRow, picked: { index: number; marker: WarpMarker } | null): string {
  const count = row.markers.length;
  if (picked === null) return `マーカー ${count} 個 (帯を押すと足す)`;
  return `マーカー ${picked.index + 1} / ${count} · 音の ${placeText(picked.marker, row.source)}`;
}
