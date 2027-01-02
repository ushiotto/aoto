// 伸び縮みさせてくり返すクリップの、折り返しに重ねる長さ。DOM に依存しない。
//
// 決めるのはエンジン (`voices::stretch` の `lap_anchor`) で、答えの表 (src/bindings/CLIP_REGIONS.ts の `lap`) と clipWave.test.ts が
// 突き合わせる。ずれたら、こちらを直す。エンジンは、鳴る長さを出力のレートで数え、読む速さもそれで決まるので、出力のレートも要る:
// 同じ音でも、重ねるか下げるかが、レートで分かれることがある。
import { WARP_JOIN } from "../parameters";
import type { AssetSource, AudioClip, FrameSpan, SampleOutline, WarpMarker } from "../types";
import { secondsText } from "./sampler";
import { markerMap, speedOf } from "./warp";
import type { BeatMap } from "./warp";
import type { Join } from "./waveform";

/** つなぎ方を決めるもののうち、クリップとファイルの大きさからは分からないもの。 */
export interface Hits {
  /** 知っている打音の頭 (ファイルのフレーム、早いものから)。 */
  onsets: readonly number[];
  /** ここまでの打音は、すべて `onsets` にある。うしろは、抜けているかもしれない。 */
  known: number;
  /** 頭と終わりの、それぞれすぐ手前の打音を、アプリに確かめた範囲。その 2 つは `onsets` にある。 */
  checked: readonly FrameSpan[];
  /** 出力のレート。出力が開いていなければ null で、ファイルと同じレートで鳴るものとする。 */
  output: number | null;
}

export const NO_HITS: Hits = { onsets: [], known: Infinity, checked: [], output: null };

/**
 * 音の全体の絵 `outline` と、ループの範囲を頼んだ答え `parts` (どちらも同じ中身のもの) から分かる打音。
 *
 * 前のループの答えも、その打音が音のそこにあることは変わらないので、知っている打音に足す: ループを少しずつ動かしているあいだ、次の答えが
 * 届くまで、重なりが跳ばない。ただし、確かめた範囲になるのは、頼んだ範囲だけ。
 */
export function hitsOf(outline: SampleOutline | null, parts: readonly SampleOutline[], output: number | null): Hits {
  if (outline === null) return { ...NO_HITS, output };
  const { onsets, onsets_left_out: left } = outline;
  if (left === 0) return { ...NO_HITS, onsets, output };
  const known = onsets.at(-1) ?? 0;
  const ends = parts.flatMap(({ hit_before: before, last_hit: last }) => [before, last]);
  const later = new Set(ends.filter((hit) => hit !== null && hit > known));
  const found = Array.from(later, Number).toSorted((a, b) => a - b);
  return { onsets: [...onsets, ...found], known, checked: parts.map(({ span }) => span), output };
}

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
  /** 知らない打音があって、これより短いかもしれないか。アプリに尋ねれば分かる ({@link hitsOf})。 */
  unsure: boolean;
}

/** 読む速さの、1 を分ける数 (エンジンの `ONE`)。 */
const STEPS = 2 ** 32;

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

/**
 * ループの終わりを含む、マーカーのあいだを、もとの速さで読んでも、曲から離れないか。離れないなら、エンジンはそこを伸び縮みさせず、折り返しも
 * もとの音のまま鳴らす (`voices::section`)。区間は、鳴らすところの頭 `from` と、ループの終わり `end` で切る (ファイルのフレーム)。
 *
 * `pace` と `speed` は、出力の 1 フレームに進む拍と、読むファイルのフレーム数。
 */
function endsPlainly(
  markers: readonly WarpMarker[],
  map: BeatMap,
  [from, end]: readonly [from: number, end: number],
  { pace, speed }: { pace: number; speed: number },
): boolean {
  const last = map.beatAt(end);
  const inner = markers.slice(1, -1).map(({ beat }) => beat);
  const turn = last - pace / 2;
  const begins = Math.max(map.beatAt(from), inner.findLast((beat) => beat <= turn) ?? -Infinity);
  const ends = Math.min(last, inner.find((beat) => beat > turn) ?? Infinity);
  const drift = (ends - begins) / pace - (map.frameAt(ends) - map.frameAt(begins)) / speed;
  return Math.abs(drift) < WARP_JOIN.miss;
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

/** `tempo` の曲で、伸び縮みさせてくり返すときのつなぎ方。折り返すところを伸び縮みさせないなら null。 */
export function lapOf(
  audio: AudioClip,
  { sample_rate: rate }: AssetSource,
  tempo: number,
  { from, loop: [start, end], plain }: Looped,
  { onsets, known, checked, output }: Hits,
): Lap | null {
  const markers = audio.warp?.enabled === true ? audio.warp.markers : [];
  const map = markerMap(markers);
  const own = speedOf(audio);
  if (map === null || runsAlong(markers, (own * rate * 60) / tempo)) return null;
  const heardAt = output ?? rate;
  /** 出力の 1 フレームに読む、ファイルのフレーム数。エンジンは 1/2³² きざみに丸めて数えるので、割り切れる比でも、端数の側が決まる。 */
  const speed = Math.round(((own * rate) / heardAt) * STEPS) / STEPS;
  const pace = tempo / 60 / heardAt;
  if (endsPlainly(markers, map, [from, end], { pace, speed })) return null;
  const frames = (seconds: number) => Math.max(1, Math.round(seconds * heardAt));
  // 打音の頭のすぐ後ろは、補間が頭にかからないところまで空ける。
  const clear = frames(WARP_JOIN.away) + halfAt(speed);
  /** `before` より手前の、いちばん近い打音。 */
  const hitBefore = (before: number) => onsets.findLast((onset) => onset >= from && onset < before);
  const head = Math.min(start, Math.max(start - plain.overlap, (hitBefore(start) ?? -Infinity) + clear));
  // 終わりの手前は、読める音の 1/3 まで。曲が進むより遅く読む音は、読み終わるより先に折り返すので、そこまでの時間の半分も超えない。
  const hit = Math.max(start, hitBefore(end) ?? from);
  const read = Math.floor((end - hit - clear) / speed);
  const time = Math.floor((map.beatAt(end) - map.beatAt(hit)) / pace) - clear;
  const room = Math.min(Math.trunc(read / 3), Math.floor(time / 2));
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
    unsure: over > 0 && known < end && !checked.some((span) => span.start === start && span.end === end),
  };
}

/** つなぎ方が、設定のとおりではないときの説明。 */
export function lapNote({ over, dipped, shorter }: Lap): string | null {
  if (dipped)
    return `重ねる音が ${secondsText(WARP_JOIN.shortest)} に満たないので、クロスフェードをせず、つなぎ目で音量を短く下げてつなぎます`;
  if (!shorter) return null;
  return `伸び縮みさせるループのクロスフェードは、実際は ${secondsText(over)} (${secondsText(WARP_JOIN.longest)} まで。つなぎ目の手前の打音は重ねない)`;
}
