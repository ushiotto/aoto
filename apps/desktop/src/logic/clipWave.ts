// オーディオクリップの波形の絵: 実際に鳴る区間、始まり、ループ、フェード、切れるところと、ハンドルの置き場所。DOM に依存しない。
//
// 動かしている途中の値でも描くので、アプリには尋ねず、ここで求める。何が鳴るかを決めるのは Rust (`AudioClip::spans` と
// エンジンの発音) で、その答えの表 (src/bindings/CLIP_REGIONS.ts) と clipWave.test.ts が突き合わせる。ずれたら、こちらを直す。
import { CLIP_LIMIT, SAMPLE_JOIN } from "../parameters";
import type { AssetSource, AudioClip, FrameSpan } from "../types";
import type { ClipKnob } from "./chain";
import { passOf, type ClipTime, type Pass } from "./clipPass";
import { showParam } from "./paramValue";
import { secondsOf, secondsText } from "./sampler";
import { beatMap, ownMap, speedOf, type BeatMap } from "./warp";
import { lapNote, lapOf, NO_HITS, type Hits, type Lap } from "./warpJoin";
import { asPlace, joinLoop, joinNote, type Join, type Stretch, type WaveHandle } from "./waveform";

type Frames = readonly [start: number, end: number];

/** 端にひとりでに付く短いフェード ({@link SAMPLE_JOIN} の `edge`) の、鳴る長さに対する上限 (エンジンの `Sampler::reel`)。 */
const EDGE_SHARE = 0.25;
/** これに満たない拍の足りなさは、丸めただけ (Rust の `cut_clips` と同じ。答え合わせ: src/test/cutClips.test.ts)。 */
const BEAT_SLACK = 1e-6;

/** 実際に鳴るところ。どれも、ファイルのフレーム。 */
interface ClipRegions {
  played: Frames;
  start: number;
  /** くり返すところ。くり返さないなら null。 */
  loop: Frames | null;
  /** 伸び縮みさせないときのつなぎ方。 */
  join: Join | null;
  /** 伸び縮みさせるときのつなぎ方。させないなら null。 */
  lap: Lap | null;
  /** 鳴り始めの立ち上がりの長さ。くり返すなら、折り返したあとも続く。 */
  rise: number;
  /** 終わりの消える部分の長さ。くり返すあいだは、終わりに着かない。 */
  fall: number;
}

/** 重なるところ。無ければ null。 */
function within({ start, end }: FrameSpan, [low, high]: Frames): Frames | null {
  const [from, to] = [Math.max(start, low), Math.min(end, high)];
  return from < to ? [from, to] : null;
}

/** `source` のファイルで、`tempo` の曲で実際に鳴るところ。区間がファイルの外なら null (何も鳴らない)。 */
export function clipRegions(
  audio: AudioClip,
  source: AssetSource,
  tempo: number,
  hits: Hits = NO_HITS,
): ClipRegions | null {
  const played = within(audio.region, [0, source.frames]);
  if (played === null) return null;
  const [from, to] = played;
  const start = audio.start >= from && audio.start < to ? audio.start : from;
  const span = audio.looping ? within(audio.loop_span, played) : null;
  const loop = start < (span?.[1] ?? 0) ? span : null;
  const join = loop && joinLoop(audio.loop_fade_ms, loop[1] - loop[0], loop[0] - from, source.sample_rate);
  // フェードは、鳴る時間。そのあいだに読むファイルの長さは、ワープで変わる。
  const map = clipMap(audio, source, tempo, loop);
  const beats = (seconds: number) => (seconds * tempo) / 60;
  /** 鳴り始めから、区間の終わりまで。 */
  const length = map.beatAt(to) - map.beatAt(start);
  const rise = beats(audio.fade_in_ms / 1000);
  const edge = Math.min(beats(SAMPLE_JOIN.edge), length * EDGE_SHARE);
  const fall = Math.max(edge, Math.min(beats(audio.fade_out_ms / 1000), length));
  return {
    played,
    start,
    loop,
    join,
    lap: loop && join && !isTone(loop, source) ? lapOf(audio, source, tempo, { from, loop, plain: join }, hits) : null,
    rise: map.frameAt(map.beatAt(start) + (loop === null ? Math.min(rise, length) : rise)) - start,
    fall: to - map.frameAt(map.beatAt(to) - fall),
  };
}

/** 重ねるあいだに読む、ループの終わりの長さ。 */
const crossed = ({ join, lap }: ClipRegions): number => lap?.heard ?? join?.overlap ?? 0;

/** 波形 1 周として鳴る、短いループか。 */
const isTone = (loop: Frames | null, { sample_rate: rate }: AssetSource): boolean =>
  loop !== null && loop[1] - loop[0] < SAMPLE_JOIN.long_loop * rate;

/** 波形 1 周として鳴る短いループは、ワープを入れても伸び縮みしない (エンジンの `Patch::of_clip`): 周の長さが、音の高さなので。 */
function clipMap(audio: AudioClip, source: AssetSource, tempo: number, loop: Frames | null): BeatMap {
  return (isTone(loop, source) ? ownMap : beatMap)(audio, source, tempo);
}

/** 頭から 1 度鳴らしたとき。くり返すか、何も鳴らなければ null。 */
function onceOf(audio: AudioClip, source: AssetSource, time: ClipTime): Pass | null {
  const regions = clipRegions(audio, source, time.tempo);
  return regions?.loop === null ? passOf(audio, source, time, [regions.start, regions.played[1]]) : null;
}

/** 頭から 1 度鳴らしきるのに要る拍 (Rust の `AudioClip::lasting`)。くり返すか、何も鳴らなければ null。 */
export const clipTime = (audio: AudioClip, source: AssetSource, time: ClipTime): number | null =>
  onceOf(audio, source, time)?.needed ?? null;

/** 音量が変わるところ: 立ち上がり・消える部分・ループの重なり。入りと出は、同じところに重なることがある。 */
export interface Fade extends Stretch {
  what: "rise" | "fall" | "join";
}

export interface ClipDrawing {
  played: Stretch | null;
  loop: Stretch | null;
  /** 立ち上がり・消える部分・重ねるところ。 */
  fades: Fade[];
  /** クリップの終わりで音が切れるところ。切れなければ null。 */
  cut: number | null;
}

/** 波形に重ねて描くもの (ファイルの長さを 1 とする)。 */
export function clipDrawing(audio: AudioClip, source: AssetSource, time: ClipTime, hits?: Hits): ClipDrawing {
  const { length, tempo } = time;
  const regions = clipRegions(audio, source, tempo, hits);
  if (regions === null) return { played: null, loop: null, fades: [], cut: null };
  const { played, start, loop, rise, fall } = regions;
  const span = (from: number, to: number): Stretch => ({ from: from / source.frames, to: to / source.frames });
  const last = (loop ?? played)[1];
  const overlap = crossed(regions);
  const pass = onceOf(audio, source, time);
  const cut = pass && pass.needed > length + BEAT_SLACK ? pass.frameAfter(length) / source.frames : null;
  return {
    played: span(...played),
    loop: loop && span(...loop),
    fades: [
      ...(rise > 0 ? [{ what: "rise" as const, ...span(start, Math.min(last, start + rise)) }] : []),
      ...(loop === null && audio.fade_out_ms > 0 ? [{ what: "fall" as const, ...span(last - fall, last) }] : []),
      ...(overlap > 0 ? [{ what: "join" as const, ...span(last - overlap, last) }] : []),
    ],
    cut,
  };
}

/** 音の終わりまで鳴らす方法。クリップの長さの上限を超えるなら、伸ばすことは勧めない。 */
const wayToTheEnd = (needed: number): string =>
  needed <= CLIP_LIMIT.audio
    ? `終わりまで鳴らすには、${needed} 拍要ります`
    : `終わりまでは ${needed} 拍で、クリップの上限 (${CLIP_LIMIT.audio} 拍) を超えます。鳴らす区間を縮めるか、いくつかのクリップに分けて置いてください`;

/** 設定のとおりには鳴らないところと、直し方。 */
export function clipNotes(audio: AudioClip, source: AssetSource, time: ClipTime, hits?: Hits): string[] {
  const { length, tempo } = time;
  const regions = clipRegions(audio, source, tempo, hits);
  if (regions === null)
    return [
      "鳴らす区間が、いまのファイルの終わりより後ろにあるので、鳴りません。区間の終点と始点を、置き直してください",
    ];
  const needed = clipTime(audio, source, time);
  const { join, lap } = regions;
  // ループの手前の音が足りないのは、伸び縮みさせなくても同じ。
  const plain = join && joinNote(join, audio.loop_fade_ms, source.sample_rate);
  const joined = (lap && lapNote(lap)) ?? plain;
  return [
    ...(regions.start === audio.start ? [] : ["鳴り始めが区間の外にあるので、区間の頭から鳴ります"]),
    ...(audio.looping && regions.loop === null
      ? ["ループが、鳴り始めより前か、区間の外にあるので、くり返しません"]
      : []),
    ...(joined === null ? [] : [joined]),
    ...(audio.warp?.enabled === true && isTone(regions.loop, source)
      ? ["ループが 50 ms より短く、くり返しが音の高さになるので、ワープは効きません"]
      : []),
    ...(needed !== null && needed > length + BEAT_SLACK
      ? [`クリップの長さ ${length} 拍で切れます。${wayToTheEnd(Math.ceil(needed * 100) / 100)}`]
      : []),
  ];
}

/** オーディオクリップの波形のハンドル。 */
export interface ClipHandle extends WaveHandle {
  param: ClipKnob;
}

/** いま動かせるハンドル: 効くものだけ。 */
export function clipHandles(audio: AudioClip, source: AssetSource, tempo: number, hits?: Hits): ClipHandle[] {
  const { frames } = source;
  /** 置いた場所。短いファイルに差し替わって外へ出たものは、右端に見せる。 */
  const place = (param: ClipKnob, frame: number) => ({
    param,
    at: Math.min(1, frame / frames),
    value: frame / frames,
    pull: asPlace,
  });
  const { region, loop_span: span } = audio;
  const regions = clipRegions(audio, source, tempo, hits);
  const edges: ClipHandle[] = [
    { ...place("clip_region_start", region.start), name: "区間の始点", mark: "[", kind: "start" },
    { ...place("clip_region_end", region.end), name: "区間の終点", mark: "]", kind: "end" },
  ];
  if (regions === null) return edges;
  const { played, start, loop, lap, rise, fall } = regions;
  const looped: ClipHandle[] = [
    { ...place("clip_loop_start", span.start), name: "ループの始点", mark: "(", kind: "loop-start" },
    { ...place("clip_loop_end", span.end), name: "ループの終点", mark: ")", kind: "loop-end" },
  ];
  const last = (loop ?? played)[1];
  // つまみ 1 本ぶんは 1 秒。端のフェードは鳴る時間、クロスフェードは、ループの頭の手前の音の、ファイルの中の時間。
  // ワープで速さが場所ごとに違うので、動いた先までを、マーカーをまたいで、対応から求める。
  const { beatAt } = clipMap(audio, source, tempo, loop);
  /** `frame` から、枠の幅の `share` だけ右までの、鳴る時間 (秒)。 */
  const heard = (frame: number, share: number) => ((beatAt(frame + share * frames) - beatAt(frame)) * 60) / tempo;
  const [risen, falling] = [Math.min(last, start + rise), audio.fade_out_ms > 0 ? last - fall : last];
  const fadeIn: ClipHandle = {
    param: "clip_fade_in_ms",
    name: "フェードイン",
    mark: "/",
    kind: "fade-in",
    at: risen / frames,
    value: audio.fade_in_ms,
    pull: (share) => heard(risen, share),
  };
  const fadeOut: ClipHandle = {
    param: "clip_fade_out_ms",
    name: "フェードアウト",
    mark: "\\",
    kind: "fade-out",
    at: falling / frames,
    value: audio.fade_out_ms,
    pull: (share) => -heard(falling, share),
  };
  const joined = last - crossed(regions);
  const crossfade: ClipHandle = {
    param: "clip_loop_fade_ms",
    name: "ループのクロスフェード",
    mark: "x",
    kind: "fade",
    at: joined / frames,
    value: audio.loop_fade_ms,
    pull: (share) => -(lap ? heard(joined, share) * speedOf(audio) : share * secondsOf(source)),
  };
  return [
    ...edges,
    { ...place("clip_start", audio.start), name: "鳴り始め", mark: ">", kind: "begin" },
    ...(audio.looping ? looped : []),
    fadeIn,
    loop === null ? fadeOut : crossfade,
  ];
}

/** ハンドルの読み上げとツールチップ (`500 ms (フレーム 24000)`、`10 ms`)。フレームは、CLI に書く数。 */
export function clipHandleText({ param, kind, value }: WaveHandle, source: AssetSource): string {
  if (kind === "fade" || kind === "fade-in" || kind === "fade-out") return showParam(param, value).full;
  return `${secondsText(value * secondsOf(source))} (フレーム ${Math.round(value * source.frames)})`;
}
