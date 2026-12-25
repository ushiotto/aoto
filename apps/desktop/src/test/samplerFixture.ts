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
