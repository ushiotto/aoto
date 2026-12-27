// オーディオクリップのワープの操作。1 回の操作は、いつも Command 1 つ (Undo の 1 段)。
//
// マーカーに ID はないので、番号でしか指せない。画面が覚えるのは、番号ではなく、見ていたマーカーそのもの (フレームと拍) と、
// 見ていた音で、番号は、送る直前の並びから求める: 並びが替わっても、別のマーカーには届かない。
import type { ClipId, Project, TrackId, WarpMarker, WarpScale } from "../types";
import type { Intent, IntentCommand, ScreenCommand } from "./action";
import { clipSoundOf, soundClipIn } from "./clips";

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

/** 見ていたマーカー 1 つ。 */
export interface SeenMarker {
  at: WarpAt;
  marker: WarpMarker;
}
export const sameMarker = (a: WarpMarker, b: WarpMarker): boolean => a.frame === b.frame && a.beat === b.beat;

/** 見ていたマーカー `seen` を、いまの番号で指す操作。もう無ければ、何も送らない。 */
const onMarker =
  (at: WarpAt, seen: WarpMarker, build: (marker: number) => IntentCommand): Intent =>
  (project) => {
    const index = warpNow(project, at)?.markers.findIndex((marker) => sameMarker(marker, seen)) ?? -1;
    return index === -1 ? null : build(index + 1);
  };

export const removeMarker = (at: WarpAt, seen: WarpMarker): Intent =>
  onMarker(at, seen, (marker) => ({ type: "warp_marker_remove", ...refs(at), marker }));

/** マーカーの拍を、打った数にする (0 も、負の数もある) 操作と、その結果。読めない・同じなら null。 */
export function typeBeat(at: WarpAt, seen: WarpMarker, typed: string): { move: Intent; next: WarpMarker } | null {
  const beat = typed.trim() === "" ? Number.NaN : Number(typed);
  if (!Number.isFinite(beat) || typed.trim() === beatEdit(seen.beat)) return null;
  const next = { frame: seen.frame, beat };
  return { move: onMarker(at, seen, (marker) => ({ type: "warp_marker_move", ...refs(at), marker, ...next })), next };
}

/** 打ち込む欄に、はじめに入れる文字。 */
export const beatEdit = (beat: number): string => String(Number(beat.toFixed(6)));
