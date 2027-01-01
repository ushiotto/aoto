// サンプラーと音声ファイルの、テスト用の中身。
import { soundClipIn } from "../logic/clips";
import type { Source } from "../logic/sampler";
import type { Asset, AssetId, AssetSource, ClipTempo, ReadAnswer, Request, View } from "../types";

/** サンプラーの設定の既定値 (パラメータの表から)。 */
export const SAMPLER = {
  table: null,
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

/** シンセの設定の既定値。 */
export const SYNTHS = {
  fm_ratio: 1,
  fm_fine: 0,
  fm_index: 2,
  fm_shape: "smooth",
  fm_attack_ms: 0,
  fm_decay_ms: 500,
  fm_sustain: 1,
  wt_table: "shapes",
  wt_position: 0,
  wt_warp: 0,
  wt_amount: 0,
  wt_attack_ms: 0,
  wt_decay_ms: 500,
  wt_sustain: 0,
  an_wave1: "sawtooth",
  an_wave2: "sawtooth",
  an_level2: 1,
  an_semi2: 0,
  an_fine2: 7,
  an_width: 0.5,
  an_sub: 0,
  an_noise: 0,
  an_filter: "lp12",
  an_cutoff_hz: 2000,
  an_resonance: 0,
  an_drive_db: 0,
  an_track: 0,
  an_amount: 0,
  an_attack_ms: 0,
  an_decay_ms: 500,
  an_sustain: 0,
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
  ...SYNTHS,
  sample,
  ...overrides,
});

/** どの音にもある、打音の頭 (フレーム)。`pad` の音だけは、入りきらない頭がある。 */
const ONSETS = [6000, 30_000, 42_000];
/** `pad` の音の全体の絵に、入りきらない頭。範囲を頼めば、どの音でも答える。 */
const LATE = [45_000, 46_000];

/** 範囲を頼んだときの、細かい絵。 */
const CLOSE: [number, number][] = [
  [-500, 1000],
  [-250, 500],
];

/** 波形の絵を頼まれた答え。本物と同じく、読み込んだ音のものだけがあり、いまの中身を名乗る。形は、どの音も同じ。 */
export function outlineOf(
  current: View,
  { asset: asked, part }: Extract<Request, { op: "sample_outline" }>,
): ReadAnswer | null {
  const found = current.project.assets?.find((one) => typeof asked !== "number" && one.id === asked.id);
  const state = current.samples?.find((one) => one.asset === found?.id)?.state;
  if (found === undefined || state !== "ready") return null;
  const { content, frames } = found.source;
  const span = { start: part?.start ?? 0, end: part?.end ?? frames };
  const all = [...ONSETS, ...LATE];
  const before = (end: number) => all.findLast((hit) => hit < end) ?? null;
  const sound = {
    hit_before: before(span.start),
    last_hit: before(span.end),
    points: part ? CLOSE : [[-500, 1000] satisfies [number, number]],
    onsets: [...ONSETS, ...(part ? LATE : [])].filter((hit) => hit >= span.start && hit < span.end),
    onsets_left_out: content.sha256 === "pad" && !part ? 904 : 0,
  };
  const outline = { asset: found.id, content, span, ...sound };
  return { document: current.document, revision: current.revision, sample_outline: outline };
}

/** クリップのテンポを頼まれた答え。読み込んだ音のものだけがある。`pad` は分からない。ほかは 150 BPM で、名前は 75。 */
export function tempoOf(current: View, { scene }: Extract<Request, { op: "clip_tempo" }>): ReadAnswer | null {
  const found = typeof scene === "object" && "clip" in scene ? soundClipIn(current.project, scene.clip) : null;
  const state = current.samples?.find((one) => one.asset === found?.asset.id)?.state;
  if (found === null || state !== "ready") return null;
  const { source, id } = found.asset;
  const heard = { asset: id, content: source.content, span: found.clip.audio.region, sample_rate: source.sample_rate };
  const clip_tempo: ClipTempo =
    source.content.sha256 === "pad"
      ? { ...heard, estimate: { state: "unknown", why: { reason: "too_short" } }, offers: [] }
      : {
          ...heard,
          named_bpm: 75,
          estimate: { state: "known", bpm: 150, half: 75, double: 300, first_frame: 4800, steady: true },
          beside_name: "double",
          offers: [
            { from: "name", bpm: 75, first_frame: 4800, length_beats: 2 },
            { from: "estimate", bpm: 150, first_frame: 4800 },
          ],
        };
  return { document: current.document, revision: current.revision, clip_tempo };
}

/** 表の絵を頼まれた答え。読み込んだ表のものだけがある。はじめの波形は下の端、あとの波形は上の端。 */
export function tableBy(
  { project, samples, document, revision }: View,
  { asset: asked }: Extract<Request, { op: "table_outline" }>,
): ReadAnswer | null {
  const found = project.assets?.find((one) => typeof asked !== "number" && one.id === asked.id);
  const state = samples?.find((one) => one.asset === found?.id && one.form === "table")?.state;
  if (found === undefined || state !== "ready") return null;
  const waves = ["0".repeat(256), "z".repeat(256)];
  return { document, revision, table_outline: { asset: found.id, content: found.source.content, waves } };
}
