// 伸び縮みさせてくり返すクリップの、折り返しに重ねる長さ。DOM に依存しない。
//
// 決めるのはエンジン (`voices::stretch` の `lap_anchor`) で、答えの表 (src/bindings/CLIP_REGIONS.ts の `lap`) と clipWave.test.ts が
// 突き合わせる。ずれたら、こちらを直す。エンジンは、鳴る長さを出力のレートで数え、読む速さもそれで決まるので、出力のレートも要る:
// 同じ音でも、重ねるか下げるかが、レートで分かれることがある。
import { WARP_JOIN } from "../parameters";
import type { AssetSource, AudioClip, SampleOutline, WarpMarker } from "../types";
import { secondsText } from "./sampler";
import { markerMap, speedOf } from "./warp";
import type { Join } from "./waveform";

/** つなぎ方を決めるもののうち、クリップとファイルの大きさからは分からないもの。 */
export interface Hits {
  /** 打音の頭 (ファイルのフレーム、早いものから)。 */
  onsets: readonly number[];
  /** `onsets` の後ろに、入りきらなかった打音があるか。 */
  more: boolean;
  /** 出力のレート。出力が開いていなければ null で、ファイルと同じレートで鳴るものとする。 */
  output: number | null;
}

export const NO_HITS: Hits = { onsets: [], more: false, output: null };

export const hitsOf = (outline: SampleOutline | null, output: number | null): Hits =>
  outline ? { onsets: outline.onsets, more: outline.onsets_left_out > 0, output } : { ...NO_HITS, output };

/** 伸び縮みさせるループのつなぎ方。 */
export interface Lap {
  /** 重ねる時間 (秒)。重ねなければ 0。 */
  over: number;
  /** そのあいだに読む、ループの終わりの長さ (ファイルのフレーム)。 */
  heard: number;
  /** 重ねる音が足りず、音量を短く下げてつなぐか。 */
  dipped: boolean;
  /** 設定より短いか。 */
  shorter: boolean;
  /** 知らない打音があって、これより短いかもしれないか。 */
  unsure: boolean;
}

const isNear = (a: number, b: number) => Math.abs(a / b - 1) < WARP_JOIN.same;

/** どこでも、もとの速さ (1 拍に `perBeat` フレーム) で進むか。それなら、エンジンは伸び縮みさせない。 */
function runsAlong(markers: readonly WarpMarker[], perBeat: number): boolean {
  const slopes = markers.slice(1).flatMap((next, index) => {
    const from = markers[index];
    return from ? [(next.frame - from.frame) / (next.beat - from.beat)] : [];
  });
  const [first] = slopes;
  return first !== undefined && isNear(first, perBeat) && slopes.every((slope) => isNear(slope, first));
}

/** 速さ `speed` で読むときに、片側に読むフレーム数。 */
const halfAt = (speed: number): number =>
  (WARP_JOIN.reaches.find(([fastest]) => speed <= fastest * (1 + 1e-6)) ?? WARP_JOIN.reaches.at(-1))?.[1] ?? 0;

export interface Looped {
  /** 区間の頭。これより手前の打音は、鳴らない。 */
  from: number;
  loop: readonly [start: number, end: number];
  /** 伸び縮みさせないときのつなぎ方。 */
  plain: Join;
}

/** `tempo` の曲で、伸び縮みさせてくり返すときのつなぎ方。伸び縮みさせないなら null。 */
export function lapOf(
  audio: AudioClip,
  { sample_rate: rate }: AssetSource,
  tempo: number,
  { from, loop: [start, end], plain }: Looped,
  { onsets, more, output }: Hits,
): Lap | null {
  const markers = audio.warp?.enabled === true ? audio.warp.markers : [];
  const map = markerMap(markers);
  const own = speedOf(audio);
  if (map === null || runsAlong(markers, (own * rate * 60) / tempo)) return null;
  const heardAt = output ?? rate;
  /** 出力の 1 フレームに読む、ファイルのフレーム数。 */
  const speed = (own * rate) / heardAt;
  const frames = (seconds: number) => Math.max(1, Math.round(seconds * heardAt));
  // 打音の頭のすぐ後ろは、補間が頭にかからないところまで空ける。
  const clear = frames(WARP_JOIN.away) + halfAt(speed);
  /** `before` より手前の、いちばん近い打音。 */
  const hitBefore = (before: number) => onsets.findLast((onset) => onset >= from && onset < before);
  const head = Math.min(start, Math.max(start - plain.overlap, (hitBefore(start) ?? -Infinity) + clear));
  const tail = Math.max(start, hitBefore(end) ?? from) + clear;
  const room = Math.trunc(Math.floor((end - tail) / speed) / 3);
  const most = Math.min(Math.floor((start - head) / speed), frames(WARP_JOIN.longest), room);
  const isCrossed = plain.overlap > 0;
  const dipped = plain.dipped || (isCrossed && most < frames(WARP_JOIN.shortest));
  const over = isCrossed && !dipped ? most : 0;
  return {
    over: over / heardAt,
    heard: end - map.frameAt(map.beatAt(end) - ((over / heardAt) * tempo) / 60),
    dipped,
    // 1 フレームに満たない違いは、丸めただけ。
    shorter: (over + 1) * speed < plain.overlap,
    unsure: more && over > 0 && (onsets.at(-1) ?? 0) < end,
  };
}

/** つなぎ方が、設定のとおりではないときの説明。 */
export function lapNote({ over, dipped, shorter, unsure }: Lap): string | null {
  if (dipped)
    return `重ねる音が ${secondsText(WARP_JOIN.shortest)} に満たないので、クロスフェードをせず、つなぎ目で音量を短く下げてつなぎます`;
  if (!shorter && !unsure) return null;
  const doubt = unsure ? "。打音が多く、全部は見ていないので、もっと短いことがあります" : "";
  return `伸び縮みさせるループのクロスフェードは、実際は ${secondsText(over)} (${secondsText(WARP_JOIN.longest)} まで。つなぎ目の手前の打音は重ねない)${doubt}`;
}
