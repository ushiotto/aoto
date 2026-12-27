// オーディオクリップの波形の絵: 実際に鳴る区間、始まり、ループ、フェード、切れるところと、ハンドルの置き場所。DOM に依存しない。
//
// 動かしている途中の値でも描くので、アプリには尋ねず、ここで求める。何が鳴るかを決めるのは Rust (`AudioClip::spans` と
// エンジンの発音) で、その答えの表 (src/bindings/CLIP_REGIONS.ts) と clipWave.test.ts が突き合わせる。ずれたら、こちらを直す。
import { SAMPLE_JOIN } from "../parameters";
import type { AssetSource, AudioClip, FrameSpan } from "../types";
import type { ClipKnob } from "./chain";
import { showParam } from "./paramValue";
import { secondsOf, secondsText } from "./sampler";
import { beatMap, ownMap, type BeatMap } from "./warp";
import { asPlace, joinLoop, joinNote, outlinePath, type Join, type Stretch, type WaveHandle } from "./waveform";

type Frames = readonly [start: number, end: number];
type Points = Parameters<typeof outlinePath>[0];

/** 端にひとりでに付く短いフェード ({@link SAMPLE_JOIN} の `edge`) の、鳴る長さに対する上限 (エンジンの `Sampler::reel`)。 */
const EDGE_SHARE = 0.25;
/** これに満たない拍の足りなさは、丸めただけ (Rust の `cut_clips` と同じ)。 */
const BEAT_SLACK = 1e-6;

/** 実際に鳴るところ。どれも、ファイルのフレーム。 */
interface ClipRegions {
  played: Frames;
  start: number;
  /** くり返すところ。くり返さないなら null。 */
  loop: Frames | null;
  join: Join | null;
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
export function clipRegions(audio: AudioClip, source: AssetSource, tempo: number): ClipRegions | null {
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
    rise: map.frameAt(map.beatAt(start) + (loop === null ? Math.min(rise, length) : rise)) - start,
    fall: to - map.frameAt(map.beatAt(to) - fall),
  };
}

/** 波形 1 周として鳴る、短いループか。 */
const isTone = (loop: Frames | null, { sample_rate: rate }: AssetSource): boolean =>
  loop !== null && loop[1] - loop[0] < SAMPLE_JOIN.long_loop * rate;

/** 波形 1 周として鳴る短いループは、ワープを入れても伸び縮みしない (エンジンの `Patch::of_clip`): 周の長さが、音の高さなので。 */
function clipMap(audio: AudioClip, source: AssetSource, tempo: number, loop: Frames | null): BeatMap {
  return (isTone(loop, source) ? ownMap : beatMap)(audio, source, tempo);
}

/** 頭から 1 度鳴らしきるのに要る拍。くり返すか、何も鳴らなければ null (Rust の `AudioClip::beats`)。 */
export function clipTime(audio: AudioClip, source: AssetSource, tempo: number): number | null {
  const regions = clipRegions(audio, source, tempo);
  if (regions?.loop !== null) return null;
  const { beatAt } = beatMap(audio, source, tempo);
  return beatAt(regions.played[1]) - beatAt(regions.start);
}

/** クリップの長さ (拍) と、いまのテンポ。 */
export interface ClipTime {
  length: number;
  tempo: number;
}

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
export function clipDrawing(audio: AudioClip, source: AssetSource, { length, tempo }: ClipTime): ClipDrawing {
  const regions = clipRegions(audio, source, tempo);
  if (regions === null) return { played: null, loop: null, fades: [], cut: null };
  const { played, start, loop, join, rise, fall } = regions;
  const span = (from: number, to: number): Stretch => ({ from: from / source.frames, to: to / source.frames });
  const last = (loop ?? played)[1];
  const needed = clipTime(audio, source, tempo);
  const { beatAt, frameAt } = beatMap(audio, source, tempo);
  const cut = needed !== null && needed > length + BEAT_SLACK ? frameAt(beatAt(start) + length) / source.frames : null;
  return {
    played: span(...played),
    loop: loop && span(...loop),
    fades: [
      ...(rise > 0 ? [{ what: "rise" as const, ...span(start, Math.min(last, start + rise)) }] : []),
      ...(loop === null && audio.fade_out_ms > 0 ? [{ what: "fall" as const, ...span(last - fall, last) }] : []),
      ...(join !== null && join.overlap > 0 ? [{ what: "join" as const, ...span(last - join.overlap, last) }] : []),
    ],
    cut,
  };
}

/** 設定のとおりには鳴らないところと、直し方。 */
export function clipNotes(audio: AudioClip, source: AssetSource, { length, tempo }: ClipTime): string[] {
  const regions = clipRegions(audio, source, tempo);
  if (regions === null)
    return [
      "鳴らす区間が、いまのファイルの終わりより後ろにあるので、鳴りません。区間の終点と始点を、置き直してください",
    ];
  const needed = clipTime(audio, source, tempo);
  const joined = regions.join && joinNote(regions.join, audio.loop_fade_ms, source.sample_rate);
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
      ? [`クリップの長さ ${length} 拍で切れます。終わりまで鳴らすには、${Math.ceil(needed * 100) / 100} 拍要ります`]
      : []),
  ];
}

/** オーディオクリップの波形のハンドル。 */
export interface ClipHandle extends WaveHandle {
  param: ClipKnob;
}

/** いま動かせるハンドル: 効くものだけ。 */
export function clipHandles(audio: AudioClip, source: AssetSource, tempo: number): ClipHandle[] {
  const { frames } = source;
  /** 置いた場所。短いファイルに差し替わって外へ出たものは、右端に見せる。 */
  const place = (param: ClipKnob, frame: number) => ({
    param,
    at: Math.min(1, frame / frames),
    value: frame / frames,
    pull: asPlace,
  });
  const { region, loop_span: span } = audio;
  const regions = clipRegions(audio, source, tempo);
  const edges: ClipHandle[] = [
    { ...place("clip_region_start", region.start), name: "区間の始点", mark: "[", kind: "start" },
    { ...place("clip_region_end", region.end), name: "区間の終点", mark: "]", kind: "end" },
  ];
  if (regions === null) return edges;
  const { played, start, loop, join, rise, fall } = regions;
  const looped: ClipHandle[] = [
    { ...place("clip_loop_start", span.start), name: "ループの始点", mark: "(", kind: "loop-start" },
    { ...place("clip_loop_end", span.end), name: "ループの終点", mark: ")", kind: "loop-end" },
  ];
  const last = (loop ?? played)[1];
  // つまみ 1 本ぶんは 1 秒。端のフェードは鳴る時間、クロスフェードはファイルの中の時間。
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
  const crossfade: ClipHandle = {
    param: "clip_loop_fade_ms",
    name: "ループのクロスフェード",
    mark: "x",
    kind: "fade",
    at: (last - (join?.overlap ?? 0)) / frames,
    value: audio.loop_fade_ms,
    pull: (share) => -share * secondsOf(source),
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

/** スロットの中の小さい絵の、横の区切りの数。 */
const COLUMNS = 64;

/**
 * スロットに描く、音の `from` から `to` (長さを 1 とする) の輪郭。区切りごとに、いちばん高いところと低いところを残す (短い打音も消えない)。
 * スロットは 512 個あってもよいので、どの長さの音でも、絵の細かさは同じ。
 */
export function sketchPath(points: Points, from: number, to: number): string {
  const [first, last] = [Math.floor(from * points.length), Math.ceil(to * points.length)];
  const part = to > from ? points.slice(first, last) : [];
  const columns = Math.min(COLUMNS, part.length);
  const reduced = Array.from({ length: columns }, (_, column): [number, number] => {
    const inside = part.slice(
      Math.floor((column * part.length) / columns),
      Math.max(1, Math.ceil(((column + 1) * part.length) / columns)),
    );
    return [Math.min(...inside.map(([low]) => low)), Math.max(...inside.map(([, high]) => high))];
  });
  return outlinePath(reduced);
}
