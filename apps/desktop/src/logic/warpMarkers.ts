// ワープのマーカーの帯: どこに描き、どれを選んでいて、押すと何が起きるか。DOM に依存しない。
import type { AssetSource, AudioClip, SampleOutline, WarpMarker } from "../types";
import type { Alone } from "./action";
import { beatText } from "./laneDrawing";
import { secondsOf, secondsText } from "./sampler";
import { createTrail, sameMarker, type MarkerTrail } from "./markerTrail";
import { addMarker, markersNow, type SeenMarker, type WarpAt } from "./warpCommands";
import { WARP_TEMPOS } from "../parameters";
import { brokenGap, nearHit } from "./warpRoom";

/** 帯に出すもの。ワープを入れてあるクリップにだけ、ある。 */
export interface MarkerRow {
  at: WarpAt;
  source: AssetSource;
  markers: readonly WarpMarker[];
  /** 打音の頭 (フレーム、増える順)。絵がまだ無ければ、空。 */
  hits: readonly number[];
}
const NO_HITS: readonly number[] = [];

export const markerRow = (
  at: WarpAt,
  source: AssetSource,
  { warp }: AudioClip,
  outline: SampleOutline | null,
): MarkerRow | null =>
  warp?.enabled === true ? { at, source, markers: warp.markers, hits: outline?.onsets ?? NO_HITS } : null;

/** 打音が多すぎて、印を付けないところがあるなら、その知らせ。 */
export function hitsNote({ source, hits }: MarkerRow, outline: SampleOutline | null): string[] {
  const [left, last] = [outline?.onsets_left_out ?? 0, hits.at(-1)];
  if (left === 0 || last === undefined) return [];
  const upto = secondsText(secondsOf({ ...source, frames: last }));
  return [
    `打音が多いので、頭の印は ${upto} までの ${hits.length} 個だけです。うしろの ${left} 個には、印がなく、合わせられません`,
  ];
}

/** もとのテンポが範囲の外の区間があるなら、その知らせ: 直すまで、ほかのマーカーは動かせない (レートの違う音に差し替えると、起きる)。 */
export function stuckNote({ markers, source }: MarkerRow): string[] {
  const at = brokenGap(markers, source);
  const [from, to] = [markers[at], markers[at + 1]];
  if (!from || !to) return [];
  const bpm = ((to.beat - from.beat) * 60 * source.sample_rate) / (to.frame - from.frame);
  const [slowest, fastest] = WARP_TEMPOS.map((bound) => Math.round(bound));
  return [
    `マーカー ${at + 1} と ${at + 2} のあいだは、もとのテンポが ${Number(bpm.toFixed(1))} BPM で、範囲 (${slowest}〜${fastest} BPM) の外です。そこを直すまで、ほかのマーカーは動かせません。そのどちらかを動かすか消す、または、もとのテンポを書き直してください`,
  ];
}

/** 選んでいるマーカー。並びの番号ではなく、マーカーそのものを覚える。 */
export interface MarkerChoice {
  clip: number;
  sound: string | null;
  frame: number;
  /** 足しているところで、まだ届いていなければ null。通ったと分かるまで、そこに何があっても、選ばない。 */
  beat: number | null;
  /** どれがそのマーカーかを決めるもの。 */
  trail: MarkerTrail;
  /** 見失って、送った操作の答えを待っている。 */
  astray?: true;
}

const choiceAt = ({ clip, sound }: WarpAt, frame: number, beat: number | null): MarkerChoice => ({
  clip,
  sound,
  frame,
  beat,
  trail: createTrail(),
});
export const chosenMarker = (at: WarpAt, { frame, beat }: WarpMarker): MarkerChoice => choiceAt(at, frame, beat);
/** `frame` に足す。通ったら、それを選んだものとして `arrive` に渡す。通らなければ null。 */
export const adding = (at: WarpAt, frame: number, arrive: (next: MarkerChoice | null) => void): Alone => ({
  alone: addMarker(at, frame),
  passed: ({ project }) => {
    const added = markersNow(project, at)?.find((marker) => marker.frame === frame);
    arrive(added ? chosenMarker(at, added) : null);
  },
  refused: () => {
    arrive(null);
  },
});
/** `frame` に足して、届くのを待つ。 */
export const awaited = (at: WarpAt, frame: number): MarkerChoice => choiceAt(at, frame, null);

/** ファイルの中にあるマーカー。短いファイルに差し替えると、うしろが、はみ出す。見えないものは、選べない。 */
const shownMarkers = ({ markers, source }: MarkerRow): readonly WarpMarker[] =>
  markers.filter(({ frame }) => frame <= source.frames);

/**
 * 続けて選んでいられるか。確かに同じマーカーなら、いまの姿で。送った答えを待っていて、まだ決まらないなら、そのまま持っておく。どちらでも
 * なければ null: 片方 (フレームか拍) だけが同じものは、選ばない。消えて、残りの拍が 2 倍になったのかもしれず、そのまま消すと、別の
 * マーカーが消える。
 */
export function liveMarker(held: MarkerChoice, row: MarkerRow | null): MarkerChoice | null {
  if (row === null || held.clip !== row.at.clip || held.sound !== row.at.sound) return null;
  const { frame, beat, trail } = held;
  if (beat === null) return held;
  const index = trail.locate(row.markers, held.astray ? null : { frame, beat });
  if (index === null && !trail.isWaiting()) return null;
  if (index === null) return held.astray ? held : { ...held, astray: true };
  const now = shownMarkers(row)[index];
  if (now === undefined) return null;
  if (held.astray !== true && sameMarker(now, { frame, beat })) return held;
  return { clip: held.clip, sound: held.sound, trail, ...now };
}

/** 選んでいるマーカーと、その番号 (0 始まり)。 */
export function pickedMarker(choice: MarkerChoice | null, row: MarkerRow | null) {
  const { frame, beat } = choice ?? { frame: 0, beat: null };
  if (row === null || beat === null || choice?.astray) return null;
  const shown = shownMarkers(row);
  const index = shown.findIndex((marker) => sameMarker(marker, { frame, beat }));
  const marker = shown[index];
  return marker === undefined ? null : { index, marker };
}

/** キーが届く先としての、選んでいるマーカー。 */
export function seenMarker(choice: MarkerChoice | null, row: MarkerRow | null): SeenMarker | null {
  const picked = pickedMarker(choice, row);
  if (choice === null || row === null || picked === null) return null;
  return { at: row.at, source: row.source, hits: row.hits, marker: picked.marker, trail: choice.trail };
}

/** 隣のマーカー。何も選んでいなければ、進む向きの、端のもの。 */
export function neighbourMarker(choice: MarkerChoice | null, row: MarkerRow | null, step: 1 | -1): MarkerChoice | null {
  if (row === null) return null;
  const shown = shownMarkers(row);
  const last = shown.length - 1;
  const index = pickedMarker(choice, row)?.index;
  const start = step === 1 ? -1 : last + 1;
  const next = shown[Math.max(0, Math.min(last, (index ?? start) + step))];
  return next === undefined ? choice : chosenMarker(row.at, next);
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
/** その近さの、フレーム数。 */
export const reachIn = ({ source }: MarkerRow, { width }: StripBox): number =>
  width > 0 ? (REACH / width) * source.frames : 0;

/** 帯の `x` を押した: 近くのマーカーか、足すフレーム。近くに打音の頭があれば、その頭に足す (`free` なら、押したところに)。 */
export function pressStrip(
  row: MarkerRow,
  x: number,
  strip: StripBox,
  free: boolean,
): { marker: WarpMarker } | { frame: number } | null {
  if (strip.width <= 0) return null;
  const { frames } = row.source;
  const px = (frame: number) => strip.x + (frame / frames) * strip.width;
  const near = shownMarkers(row)
    .map((marker) => ({ marker, away: Math.abs(px(marker.frame) - x) }))
    .filter(({ away }) => away <= REACH)
    .toSorted((a, b) => a.away - b.away)[0];
  if (near) return { marker: near.marker };
  const frame = Math.max(0, Math.min(frames, Math.round(((x - strip.x) / strip.width) * frames)));
  const hit = free ? null : nearHit(row.hits, frame, reachIn(row, strip), [0, frames]);
  const at = hit ?? frame;
  // 頭には、もうマーカーがあるかもしれない (そこまでが、6 px より少しだけ遠い)。
  const there = shownMarkers(row).find((marker) => marker.frame === at);
  return there ? { marker: there } : { frame: at };
}

/** 帯の絵: ファイルの中のマーカーの旗。座標は、幅 1000・高さ 10。 */
export const flagsPath = (row: MarkerRow): string =>
  shownMarkers(row)
    .map(({ frame }) => `M${((frame / row.source.frames) * 1000).toFixed(2)} 0v10`)
    .join("");

/** 打音の頭の印 (帯の下の端)。重なって見分けられないものは、1 つにする。 */
export function hitsPath({ frames }: AssetSource, hits: readonly number[]): string {
  const places = new Set(hits.map((hit) => Math.round((hit / frames) * 2000) / 2));
  return Array.from(places, (at) => `M${at} 6v4`).join("");
}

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

export const placeText = ({ frame }: WarpMarker, source: AssetSource) =>
  secondsText(secondsOf({ ...source, frames: frame }));

/** 帯の読み: 選んだマーカーか、数。 */
export function markerReading(row: MarkerRow, picked: { index: number; marker: WarpMarker } | null): string {
  const count = row.markers.length;
  if (picked === null) return `マーカー ${count} 個 (帯を押すと足す)`;
  return `マーカー ${picked.index + 1} / ${count} · 音の ${placeText(picked.marker, row.source)}`;
}
