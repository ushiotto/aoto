// オーディオクリップのワープの操作。1 回の操作は、いつも Command 1 つ (Undo の 1 段)。
//
// マーカーに ID はないので、番号でしか指せない。番号は、送る直前の並びから求める: どれが選んだマーカーかを決めるのは
// src/logic/markerTrail.ts だけで、確かでなければ、何も送らない。
import type { AssetSource, FrameSpan, ClipId, Project, TrackId, WarpMarker, WarpScale } from "../types";
import type { Alone, Ends, Intent, IntentCommand, ScreenCommand, Steps } from "./action";
import { clipSoundOf, soundClipIn } from "./clips";
import { sameMarkers, type Attempt, type MarkerTrail } from "./markerTrail";
import type { Direction } from "./trackCommands";
import { kept, markerRoom, nextHit, type Room } from "./warpRoom";

/** 見ていたクリップと、その音 (`clipSoundOf`)。 */
export interface WarpAt {
  track: TrackId;
  clip: ClipId;
  sound: string | null;
}

const refs = ({ track, clip }: WarpAt) => ({ track: { id: track }, scene: { clip } });

/** 打った数。0 より大きい数でなければ null (範囲は、アプリが確かめて、理由を言う)。 */
function amount(typed: string): number | null {
  const value = typed.trim() === "" ? Number.NaN : Number(typed);
  return Number.isFinite(value) && value > 0 ? value : null;
}

/** もとのテンポを、打った BPM にする。読めなければ null。 */
export function setWarpTempo(at: WarpAt, typed: string): ScreenCommand | null {
  const bpm = amount(typed);
  return bpm === null ? null : { type: "clip_set_warp_tempo", ...refs(at), bpm };
}

/** 鳴らす区間を、打った数の小節とする。読めなければ null。 */
export function setWarpBars(at: WarpAt, typed: string): ScreenCommand | null {
  const bars = amount(typed);
  return bars === null ? null : { type: "clip_set_warp_bars", ...refs(at), bars };
}

export const scaleWarp = (at: WarpAt, by: WarpScale): ScreenCommand => ({ type: "clip_scale_warp", ...refs(at), by });

/** 見ていたクリップが、いまも同じ音なら、そのワープ。 */
function warpNow(project: Project, at: WarpAt) {
  const found = soundClipIn(project, at.clip);
  return found !== null && clipSoundOf(project, found.clip) === at.sound ? found.clip.audio.warp : undefined;
}

/** ワープを入れる・切る。続けて押せば、そのたびに替わる。 */
export const toggleWarp =
  (at: WarpAt): Intent =>
  (project) => {
    const warp = warpNow(project, at);
    return warp ? { type: "clip_set_warp", ...refs(at), enabled: !warp.enabled } : null;
  };

/** 見ていたクリップが、いまも同じ音で、ワープが入っているなら、そのマーカー。 */
export function markersNow(project: Project, at: WarpAt): readonly WarpMarker[] | null {
  const warp = warpNow(project, at);
  return warp?.enabled === true ? warp.markers : null;
}

/** マーカーを足す。拍は書かない: いまそこに来ている拍に打つので、足しただけでは、音は変わらない。もうそこにあれば、足さない。 */
export const addMarker =
  (at: WarpAt, frame: number): Intent =>
  (project) => {
    const markers = markersNow(project, at);
    if (markers === null || markers.some((marker) => marker.frame === frame)) return null;
    return { type: "warp_marker_add", ...refs(at), frame, beat: null };
  };

/** 選んでいるマーカー 1 つ。 */
export interface SeenMarker {
  at: WarpAt;
  source: AssetSource;
  marker: WarpMarker;
  /** そのマーカーがどれかを決めるもの。続けて動かした Undo の 1 段も、この 1 つのあいだ (src/logic/action.ts の `Steps`)。 */
  trail: MarkerTrail;
  /** 音の打音の頭 (フレーム、増える順)。 */
  hits: readonly number[];
  /** 打音の頭に、抜けがないところ。 */
  known: FrameSpan;
}

/** 選んだマーカーを、送る直前の並びの中で探して作る操作。確かでなければ、何も送らない。 */
const onMarker =
  (
    { at, marker: held, trail }: SeenMarker,
    build: (index: number, now: WarpMarker, markers: readonly WarpMarker[]) => IntentCommand | null,
  ): Intent =>
  (project) => {
    const markers = markersNow(project, at);
    const index = markers && trail.locateSending(markers, held);
    const now = index === null ? undefined : markers?.[index];
    return index === null || markers === null || now === undefined ? null : build(index, now, markers);
  };

const moveTo = (at: WarpAt, index: number, { frame, beat }: WarpMarker): IntentCommand => ({
  type: "warp_marker_move",
  ...refs(at),
  marker: index + 1,
  frame,
  beat,
});

/** 動かす操作に添える: 送ったことと行く末を、そのマーカーの跡に残す。 */
export function followed({ at, trail }: Pick<SeenMarker, "at" | "trail">): Ends {
  let attempt: Attempt | null = null;
  return {
    sent(project, command) {
      const markers = markersNow(project, at);
      if (command.type !== "warp_marker_move" || markers === null) return;
      const { marker, frame, beat } = command;
      attempt = trail.send(markers, markers.with(marker - 1, { frame, beat }), marker - 1);
    },
    passed(view) {
      attempt?.passed(markersNow(view.project, at) ?? []);
    },
    refused() {
      attempt?.refused();
    },
  };
}

export const removeMarker = (seen: SeenMarker): Alone => ({
  alone: onMarker(seen, (index) => ({ type: "warp_marker_remove", ...refs(seen.at), marker: index + 1 })),
});

/** 打った拍 (0 も、負の数もある)。読めない・同じなら null。 */
export function typedBeat({ beat: before }: WarpMarker, typed: string): number | null {
  const beat = typed.trim() === "" ? Number.NaN : Number(typed);
  return Number.isFinite(beat) && typed.trim() !== beatEdit(before) ? beat : null;
}
/** 拍を `beat` にする。場所は、送るときのまま (前の矢印の答えを待っているかもしれない)。 */
export const setBeat = (seen: SeenMarker, beat: number): Alone => ({
  alone: onMarker(seen, (index, { frame }) => moveTo(seen.at, index, { frame, beat })),
  ...followed(seen),
});

/** 並び `markers` を見て決めた、`index` のマーカーの行き先。送るときに、マーカーが 1 つでも変わっていたら、送らない。 */
export const placeMarker =
  (at: WarpAt, markers: readonly WarpMarker[], index: number, to: WarpMarker): Intent =>
  (project) => {
    const now = markersNow(project, at);
    return now !== null && sameMarkers(now, markers) ? moveTo(at, index, to) : null;
  };

/** 拍はそのままで、いまの場所から決めたところへ動かす。動けなければ、何も送らない。続けて押せば、前のぶんが通ったあとの場所から進む。 */
const stepping = (seen: SeenMarker, to: (frame: number, room: Room) => number | null): Steps => ({
  steps: onMarker(seen, (index, { frame: from, beat }, markers) => {
    const room = markerRoom(markers, index, seen.source);
    const frame = room && to(from, room);
    return frame === null || frame === from ? null : moveTo(seen.at, index, { frame, beat });
  }),
  within: seen.trail,
  ...followed(seen),
});

/** 左右に 10 ms (`fine` なら 1 ms) 動かす。隣や端に着いたら、そこまで。 */
export const stepMarker = (seen: SeenMarker, direction: Direction, fine: boolean): Steps =>
  stepping(seen, (frame, room) =>
    kept(frame + direction * Math.round(seen.source.sample_rate / (fine ? 1000 : 100)), room),
  );

/** 次の (前の) 打音の頭へ動かす。隣を越えるか、次の頭がどれか分からなければ、動かさない。 */
export const hopMarker = (seen: SeenMarker, direction: Direction): Steps =>
  stepping(seen, (frame, [low, high]) => {
    const { start, end } = seen.known;
    if (frame < start || frame > end) return null;
    return nextHit(seen.hits, frame, direction, [Math.max(low, start), Math.min(high, end)]);
  });

/** 打ち込む欄に、はじめに入れる文字。 */
export const beatEdit = (beat: number): string => String(Number(beat.toFixed(6)));
