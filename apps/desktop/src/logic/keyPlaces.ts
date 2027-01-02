// キーの無い操作のうち、人がキーを付けられるもの: 効く場所と、何をするか。付けられない操作の理由は src/logic/keyRefused.ts。
import type { Area, Within } from "./localOp";
import type { REFUSED } from "./keyRefused";

/** 人もキーを付けられない操作。 */
export type Refused = (typeof REFUSED)[number]["operations"][number];

export interface Place {
  areas: readonly Area[];
  /** キーが、ボタンを押すなら、探す広さ。書いていなければ、行が自分で、することを作る。 */
  press?: Within;
}

/** 既定のキーは、どれにも付けない。 */
export const PLACES = {
  punch_toggle: { areas: ["global"] },
  envelope_arm: { areas: ["global"] },
  envelope_resume_all: { areas: ["global"] },
  tempo_up: { areas: ["global"] },
  tempo_down: { areas: ["global"] },
  transport_start: { areas: ["global"] },
  transport_stop: { areas: ["global"] },
  loop_toggle: { areas: ["global"] },
  metronome_toggle: { areas: ["global"] },
  signature_up: { areas: ["global"] },
  signature_down: { areas: ["global"] },
  track_add: { areas: ["global"] },
  audio_track_add: { areas: ["global"] },
  return_add: { areas: ["global"] },
  group_add: { areas: ["global"] },
  scene_add: { areas: ["global"] },
  sounds_open: { areas: ["global"], press: "window" },
  punch_open: { areas: ["global"], press: "window" },
  click_open: { areas: ["global"], press: "window" },
  song_record_start: { areas: ["global"], press: "window" },
  song_record_stop: { areas: ["global"], press: "window" },
  record_stop: { areas: ["global"], press: "window" },
  meter_reset: { areas: ["global"], press: "window" },
  job_cancel: { areas: ["global"], press: "window" },
  song_playhead: { areas: ["song"], press: "area" },
  song_signature_add: { areas: ["song"], press: "area" },
  song_tempo_add: { areas: ["song"], press: "area" },
  song_return: { areas: ["song"], press: "area" },
  quantize_open: { areas: ["roll"], press: "area" },
  follow_open: { areas: ["roll", "clip"], press: "area" },
  notes_clear: { areas: ["roll"], press: "area" },
  clip_clear: { areas: ["roll", "clip"], press: "area" },
  clip_loop: { areas: ["clip"], press: "area" },
  clip_warp: { areas: ["clip"], press: "area" },
  warp_halve: { areas: ["clip"], press: "area" },
  warp_double: { areas: ["clip"], press: "area" },
  warp_marker_add: { areas: ["clip"], press: "area" },
  slice_open: { areas: ["clip"], press: "area" },
  record_start: { areas: ["clip"], press: "area" },
  chain_close: { areas: ["chain"], press: "area" },
  bounce_open: { areas: ["chain"], press: "area" },
  lfo_add: { areas: ["chain"], press: "area" },
  lfo_fold: { areas: ["chain"], press: "area" },
  strip_fold: { areas: ["grid"], press: "area" },
  slot_click: { areas: ["grid"] },
  scene_launch: { areas: ["grid"] },
  track_mute: { areas: ["grid"] },
  track_solo: { areas: ["grid"] },
  track_off: { areas: ["grid"] },
  track_arm: { areas: ["grid"] },
  scene_to_song: { areas: ["scene"], press: "area" },
  scene_follow_open: { areas: ["scene"], press: "area" },
  device_open: { areas: ["chain"], press: "owner" },
  device_bypass: { areas: ["chain"], press: "owner" },
  device_remove: { areas: ["chain"], press: "owner" },
  rack_bypass: { areas: ["chain"], press: "owner" },
  rack_remove: { areas: ["chain"], press: "owner" },
  rack_ungroup: { areas: ["chain"], press: "owner" },
  rack_chain_add: { areas: ["chain"], press: "owner" },
  macro_add: { areas: ["chain"], press: "owner" },
} as const satisfies Readonly<Record<string, Place>>;
