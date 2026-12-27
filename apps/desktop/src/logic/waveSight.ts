// 波形のどこを見ているかの読みと、その外にあるもの。DOM に依存しない。
import type { AssetSource, WarpMarker } from "../types";
import { secondsOf, secondsText } from "./sampler";
import { markersWithin } from "./warpMarkers";
import type { WaveHandle } from "./waveform";
import type { WaveWindow } from "./waveWindow";

/** どこを見ているか。全体の長さと、戻り方も言う。 */
export function sightText({ start, end, frames }: WaveWindow, source: AssetSource): string {
  const at = (frame: number) => secondsText(secondsOf({ ...source, frames: frame }));
  return `${at(start)}〜${at(end)} だけを表示中 (音の全体は ${at(frames)}。「全体」で戻る)`;
}

/** 波形の上に置くもの。 */
export interface Place {
  name: string;
  frame: number;
}

/** 波形のハンドルと、帯のマーカーの場所。ファイルの外のマーカーは、見に行けないので、入らない。 */
export const placesOf = (
  { frames }: WaveWindow,
  handles: readonly WaveHandle[],
  markers: readonly WarpMarker[],
): Place[] => [
  ...handles.map(({ name, at }) => ({ name, frame: at * frames })),
  ...markersWithin(markers, frames).map(({ frame }, index) => ({ name: `マーカー ${index + 1}`, frame })),
];

/** 見えている範囲の片側の、外にあるもの。 */
export interface Beyond {
  side: "left" | "right";
  /** いくつあるか。 */
  count: number;
  /** いちばん近いものの場所。 */
  nearest: number;
  /** 何があるか。 */
  text: string;
}

/** 名前を並べる数。多ければ、残りは数だけにする。 */
const NAMED = 4;

/** 見えていないものを、左と右に分けて。無い側は、入らない。 */
export function beyond({ start, end }: WaveWindow, places: readonly Place[]): Beyond[] {
  const side = (which: Beyond["side"], away: readonly Place[]): Beyond[] => {
    const [first] = away;
    if (first === undefined) return [];
    const names = away.slice(0, NAMED).map(({ name }) => name);
    const more = away.length > NAMED ? ` ほか ${away.length - NAMED} つ` : "";
    const where = which === "left" ? "左" : "右";
    const text = `${where}の外に ${away.length} つ: ${names.join("、")}${more}`;
    return [{ side: which, count: away.length, nearest: first.frame, text }];
  };
  return [
    ...side(
      "left",
      places.filter(({ frame }) => frame < start).toSorted((a, b) => b.frame - a.frame),
    ),
    ...side(
      "right",
      places.filter(({ frame }) => frame > end).toSorted((a, b) => a.frame - b.frame),
    ),
  ];
}
