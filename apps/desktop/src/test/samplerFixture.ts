// サンプラーと音声ファイルの、テスト用の中身。
import type { Source } from "../logic/sampler";
import type { Asset, AssetId, AssetSource } from "../types";

/** サンプラーの設定の既定値 (パラメータの表から)。 */
export const SAMPLER = {
  sample: null,
  smp_start: 0,
  smp_end: 1,
  smp_root: 60,
  smp_fine: 0,
  smp_mode: "gated",
  smp_reverse: "disabled",
  smp_loop: "disabled",
  smp_loop_start: 0,
  smp_loop_end: 1,
  smp_loop_fade_ms: 10,
  smp_attack_ms: 0,
  smp_decay_ms: 500,
  smp_sustain: 1,
  smp_release_ms: 10,
  smp_gain_db: 0,
} as const;

/** 音声ファイル。中身の指紋は `sha`。 */
export const asset = (id: number, name: string, sha = String(id), source: Partial<AssetSource> = {}): Asset => ({
  id,
  source: { name, content: { bytes: 1000, sha256: sha }, channels: 2, sample_rate: 48_000, frames: 96_000, ...source },
});

/** 音 `sample` を選んだサンプラー。 */
export const samplerDevice = (sample: AssetId | null, overrides: Partial<Source> = {}): Source => ({
  id: 1001,
  bypassed: false,
  kind: "instrument",
  instrument: "sampler",
  ...SAMPLER,
  sample,
  ...overrides,
});
