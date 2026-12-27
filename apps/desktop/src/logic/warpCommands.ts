// オーディオクリップのワープの操作。1 回の操作は、いつも Command 1 つ (Undo の 1 段)。
//
// マーカーに ID はないので、番号でしか指せない。画面が覚えるのは、番号ではなく、見ていたマーカーそのもの (フレームと拍) と、
// 見ていた音で、番号は、送る直前の並びから求める: 並びが替わっても、別のマーカーには届かない。
import type { AssetSource, ClipId, Project, TrackId, WarpMarker, WarpScale } from "../types";
import type { Intent, IntentCommand, ScreenCommand } from "./action";
import { clipSoundOf, soundClipIn } from "./clips";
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

/** マーカーを足す。拍は書かない: いまそこに来ている拍に打つので、足しただけでは、音は変わらない。 */
export const addMarker = (at: WarpAt, frame: number): ScreenCommand => ({
  type: "warp_marker_add",
  ...refs(at),
  frame,
  beat: null,
});

export const sameMarker = (a: WarpMarker, b: WarpMarker): boolean => a.frame === b.frame && a.beat === b.beat;

/**
 * 選んだマーカーが、選んでから自分の操作で通ってきた場所と、これから行く場所。ここにないものは、ほかのマーカーか、ほかのだれかが動かした
 * もの。続けて動かした Undo の 1 段も、この跡 1 本のあいだ (src/logic/action.ts の `Steps`)。
 */
export interface Places {
  knows: (marker: WarpMarker) => boolean;
  add: (marker: WarpMarker) => void;
}
const placeName = ({ frame, beat }: WarpMarker) => `${frame} ${beat}`;
export function placesOf(...markers: readonly WarpMarker[]): Places {
  const known = new Set(markers.map((marker) => placeName(marker)));
  return {
    knows: (marker) => known.has(placeName(marker)),
    add: (marker) => {
      known.add(placeName(marker));
    },
  };
}

/** 選んでいるマーカー 1 つ。 */
export interface SeenMarker {
  at: WarpAt;
  source: AssetSource;
  marker: WarpMarker;
  places: Places;
  /** 音の打音の頭 (フレーム、増える順)。 */
  hits: readonly number[];
}

/** 選んだマーカーを、送る直前の並びの中で探して作る操作。もう無ければ、何も送らない。 */
const onMarker =
  (
    { at, places }: SeenMarker,
    build: (marker: number, now: WarpMarker, markers: readonly WarpMarker[]) => IntentCommand | null,
  ): Intent =>
  (project) => {
    const markers = warpNow(project, at)?.markers ?? [];
    const index = markers.findIndex((marker) => places.knows(marker));
    const now = markers[index];
    return now === undefined ? null : build(index + 1, now, markers);
  };

export const removeMarker = (seen: SeenMarker): Intent =>
  onMarker(seen, (marker) => ({ type: "warp_marker_remove", ...refs(seen.at), marker }));

/** マーカーを `next` にする。 */
export const moveMarker = (seen: SeenMarker, next: WarpMarker): Intent =>
  onMarker(seen, (marker) => ({ type: "warp_marker_move", ...refs(seen.at), marker, ...next }));

/** 打った拍 (0 も、負の数もある) のマーカー。読めない・同じなら null。 */
export function typedBeat({ frame, beat: before }: WarpMarker, typed: string): WarpMarker | null {
  const beat = typed.trim() === "" ? Number.NaN : Number(typed);
  return Number.isFinite(beat) && typed.trim() !== beatEdit(before) ? { frame, beat } : null;
}

/** 拍はそのままで、いまの場所から決めたところへ動かす。動けなければ、何も送らない。続けて押せば、前のぶんが通ったあとの場所から進む。 */
const stepping = (seen: SeenMarker, to: (frame: number, room: Room) => number | null): Intent =>
  onMarker(seen, (marker, now, markers) => {
    const room = markerRoom(markers, marker - 1, seen.source);
    const frame = room && to(now.frame, room);
    if (frame === null || frame === now.frame) return null;
    const next = { frame, beat: now.beat };
    seen.places.add(next);
    return { type: "warp_marker_move", ...refs(seen.at), marker, ...next };
  });

/** 左右に 10 ms (`fine` なら 1 ms) 動かす。隣や端に着いたら、そこまで。 */
export const stepMarker = (seen: SeenMarker, direction: Direction, fine: boolean): Intent =>
  stepping(seen, (frame, room) =>
    kept(frame + direction * Math.round(seen.source.sample_rate / (fine ? 1000 : 100)), room),
  );

/** 次の (前の) 打音の頭へ動かす。隣を越えるなら、動かさない。 */
export const hopMarker = (seen: SeenMarker, direction: Direction): Intent =>
  stepping(seen, (frame, room) => nextHit(seen.hits, frame, direction, room));

/** 打ち込む欄に、はじめに入れる文字。 */
export const beatEdit = (beat: number): string => String(Number(beat.toFixed(6)));
