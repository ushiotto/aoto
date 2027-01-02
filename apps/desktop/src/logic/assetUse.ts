// 音声ファイルを使っているトラック。aoto-core の `asset_uses` と同じところを見る: 音源のサンプラー (選んでいないあいだも)、ドラムのパッド (隠れていても)、
// スロットと曲のオーディオクリップ。使われているものは、一覧から外せない
// (答え合わせ: src/test/assetUses.test.ts)。
import type { AssetId, Project, Track } from "../types";
import { knownClips, isNoteClip } from "./clips";
import { knownPads } from "./pads";

const uses = (track: Track, asset: AssetId): boolean =>
  track.devices.some((device) => device.kind === "instrument" && device.sample === asset) ||
  knownPads(track).some(({ sample }) => sample === asset) ||
  [...knownClips(track), ...(track.song?.list ?? []).map(({ clip }) => clip)].some(
    (clip) => clip !== null && !isNoteClip(clip) && clip.audio.asset === asset,
  );

/** `asset` を使っているトラック (並びの順)。 */
export const usersOf = (project: Project, asset: AssetId): Track[] =>
  project.tracks.filter((track) => uses(track, asset));
