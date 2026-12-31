// 画面の下に出る行の例のうち、音声ファイルのコマンド (src/test/cliExamples.ts と同じ使われ方)。
import type { AssetSource, Command } from "../types";

const KICK: AssetSource = {
  name: "my kick.wav",
  content: { bytes: 144, sha256: "0123456789abcdef".repeat(4) },
  channels: 1,
  sample_rate: 48000,
  frames: 50,
};

/** 音声ファイルのコマンド (CLI だけ)。 */
export const ASSET_EXAMPLES: Command[] = [
  { type: "track_set_sample", track: 1, asset: 2 },
  { type: "track_set_sample", track: { id: 7 }, asset: { id: 40 } },
  { type: "track_clear_sample", track: { id: 7 } },
  { type: "track_set_table", track: 1, asset: 2 },
  { type: "track_set_table", track: { id: 7 }, asset: { id: 40 } },
  { type: "track_clear_table", track: { id: 7 } },
  { type: "asset_add", source: KICK },
  { type: "asset_replace", asset: { id: 40 }, source: { ...KICK, name: "-my kick.wav" } },
  { type: "asset_remove", asset: 1 },
];
