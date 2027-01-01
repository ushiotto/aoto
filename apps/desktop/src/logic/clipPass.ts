// オーディオクリップの音を 1 度鳴らすときの、拍とファイルのフレームの対応。途中でテンポの変わる曲では、周によって違う。DOM に依存しない。
import type { AssetSource, AudioClip } from "../types";
import { beatMap, speedOf } from "./warp";

/** 途中でテンポの変わる曲での、1 周: 頭から進む拍と、時間 (ミリ秒)。 */
export interface LapTime {
  beatsIn: (ms: number) => number;
  msOf: (beats: number) => number;
}

/** クリップの長さ (拍) と、鳴るところのテンポ。 */
export interface ClipTime {
  length: number;
  tempo: number;
  /** テンポの変わる曲に置いたクリップの、進み方の違う周。 */
  laps?: readonly LapTime[];
}

/** 頭から 1 度鳴らしたとき。 */
export interface Pass {
  /** 鳴らしきるのに要る拍。 */
  needed: number;
  /** `beats` 拍進んだところのフレーム。 */
  frameAfter: (beats: number) => number;
}

/** 音を `start` から `end` のフレームまで 1 度鳴らしたとき: 周によって違うなら、いちばん長く要る周。 */
export function passOf(
  audio: AudioClip,
  source: AssetSource,
  { tempo, laps = [] }: ClipTime,
  [start, end]: readonly [start: number, end: number],
): Pass {
  const [first, ...later] = laps.map((lap): Pass => {
    const perMs = (source.sample_rate * speedOf(audio)) / 1000;
    return {
      needed: lap.beatsIn((end - start) / perMs),
      frameAfter: (beats) => start + lap.msOf(beats) * perMs,
    };
  });
  // ワープを入れた音は、曲のテンポによらない。
  if (first && audio.warp?.enabled !== true)
    return later.reduce((most, own) => (own.needed > most.needed ? own : most), first);
  const { beatAt, frameAt } = beatMap(audio, source, tempo);
  return { needed: beatAt(end) - beatAt(start), frameAfter: (beats) => frameAt(beatAt(start) + beats) };
}
