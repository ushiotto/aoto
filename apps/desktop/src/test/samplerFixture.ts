// サンプラーと音声ファイルの、テスト用の中身。
import type { Source } from "../logic/sampler";
import type { Outcome } from "../logic/refusal";
import type { Asset, AssetId, AssetSource, Request, View } from "../types";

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

/** どの音にもある、打音の頭 (フレーム)。`pad` の音だけは、入りきらない頭がある。 */
const ONSETS = [6000, 30_000, 42_000];

/** 波形の絵を頼まれた答え。本物と同じく、読み込んだ音のものだけがあり、いまの中身を名乗る。形は、どの音も同じ。 */
export function outlineOf(current: View, asked: Extract<Request, { op: "sample_outline" }>["asset"]): Outcome {
  const found = current.project.assets?.find((one) => typeof asked !== "number" && one.id === asked.id);
  const state = current.samples?.find((one) => one.asset === found?.id)?.state;
  if (found === undefined || state !== "ready")
    return { ok: false, refusal: { kind: "rejected", message: "not loaded" } };
  const { content } = found.source;
  const sound = {
    points: [[-500, 1000] satisfies [number, number]],
    onsets: ONSETS,
    onsets_left_out: content.sha256 === "pad" ? 904 : 0,
  };
  return {
    ok: true,
    view: {
      ...current,
      sample_outline: { asset: found.id, content, span: { start: 0, end: found.source.frames }, ...sound },
    },
  };
}
