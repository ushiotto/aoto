// サンプラーの波形の絵: 形、鳴らす区間とループの場所、つまみ (ハンドル) の置き場所と動き。DOM に依存しない。
import { SAMPLE_JOIN } from "../parameters";
import type { AssetSource, SampleOutline } from "../types";
import type { KnobParam } from "./chain";
import { exact, showParam } from "./paramValue";
import { secondsOf, secondsText, type Sampled } from "./sampler";

type Points = SampleOutline["points"];
type Sound = Pick<AssetSource, "frames" | "sample_rate">;

/** 波形の値の、フルスケール (1.0) にあたる数 (Rust の `aoto_pcm::OUTLINE_UNIT`)。 */
const OUTLINE_FULL = 1000;

/** 絵の座標の大きさ。枠に合わせて伸び縮みする。 */
export const PLOT = { width: 1000, height: 100 };
const MIDDLE = PLOT.height / 2;

/** いちばん大きい値 (フルスケールが 1)。 */
export const peakOf = (points: Points): number =>
  points.reduce((peak, [low, high]) => Math.max(peak, -low, high), 0) / OUTLINE_FULL;

/** 絵の値の端 (Rust の `i16`)。これに届いた値は、もっと大きい音が頭打ちになったものかもしれない。 */
const OUTLINE_EDGE = { low: -32_768, high: 32_767 };
const isCapped = (points: Points): boolean =>
  points.some(([low, high]) => low <= OUTLINE_EDGE.low || high >= OUTLINE_EDGE.high);

/** 0 dB を超える音なら、いちばん大きいところの説明。絵の値が頭打ちなら、下限として書く。 */
export function overText(points: Points): string | null {
  const peak = peakOf(points);
  if (peak <= 1) return null;
  const most = `+${(20 * Math.log10(peak)).toFixed(1)} dB${isCapped(points) ? " 以上" : ""}`;
  return `0 dB を超える音です (最大 ${most})。絵は縮めてあります`;
}

/** 絵の値 1 つぶんの、座標の高さ。`peak` は、音の全体でいちばん大きい値: 拡大しても、高さは変わらない。 */
const scaleOf = (peak: number): number => MIDDLE / OUTLINE_FULL / Math.max(1, peak);

/** 絵の線に書く数。 */
const digits = (value: number) => Number(value.toFixed(2));

/** サンプルを結ぶ線。1 点が 1 フレームの絵を、段にせずに描く (左右の値が違えば、そのあいだを塗る)。`at` は、幅の中の位置。 */
export function samplePath(
  placed: readonly { at: number; point: readonly [low: number, high: number] }[],
  peak: number,
): string {
  if (placed.length === 0) return "";
  const dot = (at: number, value: number) => `${digits(at * PLOT.width)} ${digits(MIDDLE - value * scaleOf(peak))}`;
  const above = placed.map(({ at, point: [, high] }) => dot(at, high));
  const below = placed.map(({ at, point: [low] }) => dot(at, low)).toReversed();
  return `M${[...above, ...below].join("L")}Z`;
}

/**
 * 波形の輪郭。区間ごとの最大を左から右へ、最小を右から左へたどる。0 dB を超える音は、縮めて全部を見せる
 * (小さい音は、広げない: 音の大きさが見て分かる)。
 */
export function outlinePath(
  points: Points,
  peak: number = peakOf(points),
  /** 点の左の端の、幅の中の位置。 */
  edge: (index: number) => number = (index) => index / points.length,
): string {
  if (points.length === 0) return "";
  const scale = scaleOf(peak);
  const at = (index: number) => digits(edge(index) * PLOT.width);
  const y = (value: number) => digits(MIDDLE - value * scale);
  const above = points.map(([, high], index) => `V${y(high)}H${at(index + 1)}`);
  const below = points.map(([low], index) => `V${y(low)}H${at(index)}`).toReversed();
  return `M${at(0)} ${MIDDLE}${above.join("")}${below.join("")}Z`;
}

/** 音の中の区間 (長さを 1 とする)。 */
export interface Stretch {
  from: number;
  to: number;
}

export interface Regions {
  /** 鳴らす区間。空なら null (鳴らない)。 */
  played: Stretch | null;
  /** くり返す区間。ループが切・ワンショット・空なら null。 */
  loop: Stretch | null;
  /** つなぎ目で重ねる区間。重ねないなら null。 */
  fade: Stretch | null;
  /** 効くクロスフェードの長さ (ミリ秒)。ループがなければ null。 */
  fadeMs: number | null;
  /** 重ねる音が短すぎるので、重ねずに、つなぎ目の前後で音量を下げるか。 */
  dipped: boolean;
}

/** ループが効く設定か (ワンショットは、くり返さない)。 */
export const isLooped = (sampler: Sampled): boolean =>
  sampler.smp_loop === "enabled" && sampler.smp_mode !== "one_shot";
const isReverse = (sampler: Sampled) => sampler.smp_reverse === "enabled";

/** ループのつなぎ方: 重ねる長さ (フレーム) と、重ねずに、つなぎ目の前後で音量を下げるか。 */
export interface Join {
  overlap: number;
  dipped: boolean;
}

/**
 * `around` フレームのループを、`fadeMs` かけてつなぐつなぎ方。`before` は、つなぎに使える、ループの頭より手前の音の長さ。
 * エンジン (`aoto_engine::voices` の `Join::of`) と同じ式 (答え合わせ: waveform.test.ts) で、サンプラーもオーディオクリップも、これを使う。
 */
export function joinLoop(fadeMs: number, around: number, before: number, rate: number): Join {
  const wanted = Math.round((Math.fround(fadeMs) / 1000) * rate);
  const usable = Math.min(wanted, around, before);
  const dipped = wanted > 0 && around >= SAMPLE_JOIN.long_loop * rate && usable < SAMPLE_JOIN.edge * rate;
  return { overlap: dipped ? 0 : usable, dipped };
}

/** つなぎ方が、設定 `wantedMs` のとおりではないときの説明。 */
export function joinNote({ overlap, dipped }: Join, wantedMs: number, rate: number): string | null {
  if (dipped)
    return `重ねる音が ${secondsText(SAMPLE_JOIN.edge)} に満たないので、クロスフェードをせず、つなぎ目で音量を短く下げてつなぎます`;
  // 1 フレームに満たない違いは、丸めただけ。
  if (wantedMs - (overlap / rate) * 1000 <= 1000 / rate) return null;
  return `クロスフェードは、実際は ${secondsText(overlap / rate)} (ループの長さと、その手前の音の長さまで)`;
}

/**
 * 鳴る区間・くり返す区間・重ねる区間。エンジン (`aoto_engine::voices::Regions`) と同じ答えを出す: ループは鳴らす区間に収め、
 * クロスフェードは、ループの長さと、ループの頭より手前の (区間の中の) 音の長さまで。
 *
 * 動かしている途中の値でも描くので、アプリには尋ねず、ここで求める。エンジンの答えの表 (src/bindings/SAMPLE_REGIONS.ts) と
 * waveform.test.ts が突き合わせる。式は Rust のものが正で、ずれたらこちらを直す。
 */
export function regionsOf(sampler: Sampled, { frames, sample_rate: rate }: Sound): Regions {
  // エンジンの値は 32-bit float。
  const place = (share: number) => Math.round(Math.fround(share) * frames);
  const [start, end] = [place(sampler.smp_start), place(sampler.smp_end)];
  const none = { loop: null, fade: null, fadeMs: null, dipped: false };
  if (end <= start) return { played: null, ...none };
  const span = (from: number, to: number): Stretch => ({ from: from / frames, to: to / frames });
  const inside = (share: number) => Math.min(end, Math.max(start, place(share)));
  const [from, to] = [inside(sampler.smp_loop_start), inside(sampler.smp_loop_end)];
  const played = span(start, end);
  if (!isLooped(sampler) || to <= from) return { played, ...none };
  const reverse = isReverse(sampler);
  const { overlap: fade, dipped } = joinLoop(
    sampler.smp_loop_fade_ms,
    to - from,
    reverse ? end - to : from - start,
    rate,
  );
  const joined = reverse ? span(from, from + fade) : span(to - fade, to);
  return { played, loop: span(from, to), fade: fade > 0 ? joined : null, fadeMs: (fade / rate) * 1000, dipped };
}

/** 設定のとおりには鳴らないところ。 */
export function regionNotes(sampler: Sampled, sound: Sound): string[] {
  const { played, loop, fadeMs, dipped } = regionsOf(sampler, sound);
  if (played === null) return ["鳴らす区間が空なので、鳴りません。始点を、終点より前に置いてください"];
  if (!isLooped(sampler)) return [];
  if (loop === null || fadeMs === null) return ["ループの区間が空なので、くり返しません"];
  const overlap = (fadeMs / 1000) * sound.sample_rate;
  const note = joinNote({ overlap, dipped }, sampler.smp_loop_fade_ms, sound.sample_rate);
  return note === null ? [] : [note];
}

/** 波形の上のハンドル 1 つ。サンプラーのものも、オーディオクリップのものも。 */
export interface WaveHandle {
  param: KnobParam;
  name: string;
  /** ハンドルに書く文字。 */
  mark: string;
  /** 置く段: 区間の端は上、始まりはその下、クロスフェードは中央、端のフェードはその下、ループの端は下 (同じ場所にあっても、どれも掴める)。 */
  kind: "start" | "end" | "begin" | "loop-start" | "loop-end" | "fade" | "fade-in" | "fade-out";
  /** 場所 (長さを 1 とする)。 */
  at: number;
  value: number;
  /** 枠の幅の `share` だけ右へ動かすと、つまみ何本ぶん動くか。左へ動かすほど大きくなるものは、負。 */
  pull: (share: number) => number;
}

/** サンプラーの波形のハンドル。 */
export interface Handle extends WaveHandle {
  param: Extract<KnobParam, `smp_${string}`>;
}

/** いま動かせるハンドル。ループのものは、ループが効くときだけ。 */
export function handlesOf(sampler: Sampled, sound: Sound): Handle[] {
  const edge = (param: "smp_start" | "smp_end" | "smp_loop_start" | "smp_loop_end") => ({
    param,
    at: sampler[param],
    value: sampler[param],
    pull: asPlace,
  });
  const region: Handle[] = [
    { ...edge("smp_start"), name: "始点", mark: "[", kind: "start" },
    { ...edge("smp_end"), name: "終点", mark: "]", kind: "end" },
  ];
  if (!isLooped(sampler)) return region;
  const { loop, fade } = regionsOf(sampler, sound);
  const looped: Handle[] = [
    { ...edge("smp_loop_start"), name: "ループの始点", mark: "(", kind: "loop-start" },
    { ...edge("smp_loop_end"), name: "ループの終点", mark: ")", kind: "loop-end" },
  ];
  if (loop === null) return [...region, ...looped];
  const reverse = isReverse(sampler);
  const seam = reverse ? (fade?.to ?? loop.from) : (fade?.from ?? loop.to);
  const crossfade: Handle = {
    param: "smp_loop_fade_ms",
    name: "ループのクロスフェード",
    mark: "x",
    kind: "fade",
    at: seam,
    value: sampler.smp_loop_fade_ms,
    // つまみ 1 本ぶんは 1 秒。ループの中へ引くほど長い (逆再生では、つなぎ目が左にある)。
    pull: (share) => share * secondsOf(sound) * (reverse ? 1 : -1),
  };
  return [...region, ...looped, crossfade];
}

/** ハンドルの読み上げとツールチップ (`0.25 (1.5 s)`、`10 ms`)。 */
export function handleText({ param, kind, value }: WaveHandle, sound: Sound): string {
  const { full } = showParam(param, value);
  return kind === "fade" ? full : `${full} (${secondsText(exact(value) * secondsOf(sound))})`;
}

/** 場所を指すハンドル: 枠の幅が、つまみ 1 本ぶん。 */
export const asPlace = (share: number): number => share;

/** ポインターを、掴んだところから横に `x` 動かしたときに、パラメータが動くぶん (つまみ 1 本ぶんを 1 とする)。`width` は枠の幅。 */
export const handleReading = ({ pull }: WaveHandle, x: number, width: number): number[] => [pull(x / width)];

/** ハンドルの左の位置: 枠の左右の余白 (src/styles.css の `--wave-gutter`) のあいだの、`share` のところ。 */
export const gripLeft = (share: number): string =>
  `calc(var(--wave-gutter) + (100% - 2 * var(--wave-gutter)) * ${Math.round(share * 1_000_000) / 1_000_000})`;

/** 場所を CSS の百分率に。 */
export const percent = (share: number): string => `${Math.round(share * 1_000_000) / 10_000}%`;
