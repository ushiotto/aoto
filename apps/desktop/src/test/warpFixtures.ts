// ワープの計算のテストの見本: 1 秒 (48,000 フレーム) の音の、頭・真ん中・終わりにマーカー。
import { clipSoundOf } from "../logic/clips";
import type { Project, WarpMarker } from "../types";
import { audioClip, BREAK, loops } from "./clipFixtures";
import { project } from "./fixtures";

export const MARKERS = [
  { frame: 0, beat: 0 },
  { frame: 24_000, beat: 1 },
  { frame: 48_000, beat: 2 },
] as const;

/** そのマーカーのクリップ (ID 51) が、Loops の 1 行めにあるプロジェクト。null なら、もとのテンポがない。 */
export function warpSong(markers: readonly WarpMarker[] | null = MARKERS, enabled = true, asset = BREAK): Project {
  const clip = audioClip({ id: 51 });
  const warp = markers && { enabled, mode: "beats" as const, markers: [...markers] };
  const audio = { ...clip.audio, ...(warp && { warp }) };
  return project({ tracks: [loops([{ ...clip, audio }, null])], assets: [asset] });
}

export const AT = { track: 90, clip: 51, sound: clipSoundOf(warpSong(), warpSong().tracks[0]?.clips.list?.[0]) };
export const REFS = { track: { id: 90 }, scene: { clip: 51 } };
