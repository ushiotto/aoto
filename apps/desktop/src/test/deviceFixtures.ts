// テスト用の、EQ とサチュレーターとコンプレッサーと、ノートを加工するデバイス。必要なところだけ上書きして使う。
import type { Placed } from "../logic/chain";

/** 新しく挿した EQ (値は、表の既定値)。 */
export function eqDevice(overrides: Partial<Placed<"eq">> = {}): Placed<"eq"> {
  return {
    id: 1006,
    bypassed: false,
    kind: "eq",
    eq_low_cut: "disabled",
    eq_low_cut_hz: 80,
    eq_low_cut_q: 0.70710677,
    eq_low_shelf: "enabled",
    eq_low_shelf_hz: 120,
    eq_low_shelf_db: 0,
    eq_low_shelf_q: 0.70710677,
    eq_bell1: "enabled",
    eq_bell1_hz: 500,
    eq_bell1_db: 0,
    eq_bell1_q: 1,
    eq_bell2: "enabled",
    eq_bell2_hz: 3000,
    eq_bell2_db: 0,
    eq_bell2_q: 1,
    eq_high_shelf: "enabled",
    eq_high_shelf_hz: 8000,
    eq_high_shelf_db: 0,
    eq_high_shelf_q: 0.70710677,
    eq_high_cut: "disabled",
    eq_high_cut_hz: 12_000,
    eq_high_cut_q: 0.70710677,
    ...overrides,
  };
}

/** 新しく挿したサチュレーター (値は、表の既定値)。 */
export function saturatorDevice(overrides: Partial<Placed<"saturator">> = {}): Placed<"saturator"> {
  return {
    id: 1007,
    bypassed: false,
    kind: "saturator",
    sat_shape: "tanh",
    sat_drive_db: 0,
    sat_output_db: 0,
    sat_mix: 1,
    ...overrides,
  };
}

/** 新しく挿したリミッター (値は、表の既定値)。 */
export function limiterDevice(overrides: Partial<Placed<"limiter">> = {}): Placed<"limiter"> {
  return {
    id: 1009,
    bypassed: false,
    kind: "limiter",
    lim_input_db: 0,
    lim_ceiling_db: 0,
    lim_release_ms: 100,
    ...overrides,
  };
}

/** 新しく挿したコンプレッサー (値は、表の既定値。鍵は自分の入力)。 */
export function compressorDevice(overrides: Partial<Placed<"compressor">> = {}): Placed<"compressor"> {
  return {
    id: 1008,
    bypassed: false,
    kind: "compressor",
    key: null,
    comp_threshold_db: -18,
    comp_ratio: 4,
    comp_knee_db: 6,
    comp_attack_ms: 10,
    comp_release_ms: 120,
    comp_lookahead_ms: 0,
    comp_detector: "peak",
    comp_link: 1,
    comp_key_low_cut: "disabled",
    comp_key_low_cut_hz: 100,
    comp_key_high_cut: "disabled",
    comp_key_high_cut_hz: 8000,
    comp_makeup_db: 0,
    comp_mix: 1,
    ...overrides,
  };
}

/** 新しく挿したスケール (値は、表の既定値)。 */
export function scaleDevice(overrides: Partial<Placed<"scale">> = {}): Placed<"scale"> {
  return {
    id: 1009,
    bypassed: false,
    kind: "scale",
    scale_transpose: 0,
    scale_root: "c",
    scale_type: "chromatic",
    scale_outside: "nearest",
    ...overrides,
  };
}

/** 新しく挿したコード (値は、表の既定値)。 */
export function chordDevice(overrides: Partial<Placed<"chord">> = {}): Placed<"chord"> {
  return {
    id: 1010,
    bypassed: false,
    kind: "chord",
    chord1: 0,
    chord1_vel: 1,
    chord2: 0,
    chord2_vel: 1,
    chord3: 0,
    chord3_vel: 1,
    chord4: 0,
    chord4_vel: 1,
    chord5: 0,
    chord5_vel: 1,
    chord6: 0,
    chord6_vel: 1,
    ...overrides,
  };
}

/** 新しく挿したアルペジエーター (値は、表の既定値)。 */
export function arpeggiatorDevice(overrides: Partial<Placed<"arpeggiator">> = {}): Placed<"arpeggiator"> {
  return {
    id: 1011,
    bypassed: false,
    kind: "arpeggiator",
    arp_rate: "1/16",
    arp_style: "up",
    arp_gate: 0.5,
    arp_octaves: 1,
    arp_hold: "disabled",
    arp_retrigger: "enabled",
    arp_seed: 0,
    ...overrides,
  };
}

export const delayDevice = (overrides: Partial<Placed<"delay">> = {}): Placed<"delay"> => ({
  id: 1020,
  bypassed: false,
  kind: "delay",
  delay_sync: "1/8",
  delay_time_ms: 250.0,
  delay_offset_ms: 0.0,
  delay_mode: "stereo",
  delay_feedback: 0.4,
  delay_low_cut_hz: 100.0,
  delay_high_cut_hz: 8000.0,
  delay_mix: 0.3,
  ...overrides,
});

export const reverbDevice = (overrides: Partial<Placed<"reverb">> = {}): Placed<"reverb"> => ({
  id: 1021,
  bypassed: false,
  kind: "reverb",
  reverb_size: 0.5,
  reverb_decay_s: 2.5,
  reverb_damping: 0.4,
  reverb_pre_delay_ms: 10.0,
  reverb_width: 1.0,
  reverb_mix: 0.3,
  ...overrides,
});

export const chorusDevice = (overrides: Partial<Placed<"chorus">> = {}): Placed<"chorus"> => ({
  id: 1022,
  bypassed: false,
  kind: "chorus",
  chorus_rate_hz: 0.8,
  chorus_depth_ms: 2.0,
  chorus_voices: 2.0,
  chorus_spread: 1.0,
  chorus_dry_below_hz: 150.0,
  chorus_mix: 0.5,
  ...overrides,
});
