// 各 Command の引数を、CLI に渡す順に並べた表。
import type { ChainPlace, Command } from "../types";
import { argument, quote } from "./cliWords";

type Fields<T extends Command["type"]> = Exclude<keyof Extract<Command, { type: T }>, "type">;

/**
 * 各 Command の引数を、CLI に渡す順に並べたもの (crates/aoto-core/src/command.rs の項目の順)。
 * 実際の CLI がこの順で読めることは、crates/aoto-cli のテスト every_line_the_gui_shows_reproduces_its_request が確かめる。
 */
export const POSITIONALS: { readonly [T in Command["type"]]: readonly Fields<T>[] } = {
  track_add: ["name"],
  return_add: ["name"],
  group_add: ["name"],
  track_set_output: ["track", "group"],
  send_set: ["track", "to", "level_db"],
  send_set_pre: ["track", "to", "pre"],
  send_remove: ["track", "to"],
  track_remove: ["track"],
  track_move: ["track", "position"],
  track_duplicate: ["track"],
  track_rename: ["track", "name"],
  device_insert: ["track", "position", "kind"],
  device_set_key: ["track", "device", "source"],
  device_remove: ["track", "device"],
  device_move: ["track", "device", "position"],
  device_set_bypass: ["track", "device", "bypassed"],
  device_set_param: ["track", "device", "param", "value"],
  track_set_mix: ["track", "param", "value"],
  track_set_mute: ["track", "muted"],
  track_set_solo: ["track", "soloed"],
  track_set_arm: ["track", "armed"],
  track_set_monitor: ["track", "monitor"],
  master_set_volume: ["volume_db"],
  track_stop: ["track"],
  track_stop_now: ["track"],
  launch_set_quantize: ["quantize"],
  launch_set_empty_slots: ["empty_slots"],
  clip_set_launch_mode: ["track", "scene", "mode"],
  clip_set_launch_quantize: ["track", "scene", "quantize"],
  clip_set_follow: ["track", "scene", "count", "unit", "a", "chance_a", "b", "chance_b"],
  clip_clear_follow: ["track", "scene"],
  envelope_set: ["track", "scene", "target", "points"],
  envelope_clear: ["track", "scene", "target"],
  envelope_set_point: ["track", "scene", "target", "point"],
  envelope_move_point: ["track", "scene", "target", "point", "beat", "value"],
  envelope_remove_point: ["track", "scene", "target", "point"],
  envelope_arm: ["armed"],
  envelope_resume: ["scope"],
  arrange_add: ["track", "scene", "start"],
  arrange_remove: ["track", "placement"],
  arrange_move: ["track", "placement", "start"],
  arrange_trim: ["track", "placement", "start", "end"],
  arrange_split: ["track", "placement", "at"],
  arrange_duplicate: ["track", "placement"],
  arrange_offset: ["track", "placement", "beats"],
  arrange_scene: ["scene", "start"],
  arrange_return: ["track"],
  placements_move: ["placements"],
  placements_copy: ["placements"],
  placements_remove: ["placements"],
  rack_group: ["track", "first", "last"],
  rack_ungroup: ["track", "rack"],
  rack_remove: ["track", "rack"],
  rack_move: ["track", "rack", "position"],
  rack_chain_add: ["track", "rack", "name"],
  rack_chain_duplicate: ["track", "rack", "chain"],
  rack_chain_remove: ["track", "rack", "chain"],
  rack_chain_rename: ["track", "rack", "chain", "name"],
  rack_chain_set_gain: ["track", "rack", "chain", "gain_db"],
  rack_chain_set_mute: ["track", "rack", "chain", "muted"],
  macro_add: ["track", "rack", "name"],
  macro_remove: ["track", "macro"],
  macro_rename: ["track", "macro", "name"],
  macro_map: ["track", "macro", "device", "param"],
  macro_unmap: ["track", "macro", "device", "param"],
  macro_set: ["track", "macro", "value"],
  lfo_add: ["track", "shape", "rate"],
  lfo_remove: ["track", "lfo"],
  lfo_set_shape: ["track", "lfo", "shape"],
  lfo_set_rate: ["track", "lfo", "rate"],
  lfo_set_phase: ["track", "lfo", "phase"],
  lfo_set_seed: ["track", "lfo", "seed"],
  lfo_set_depth: ["track", "lfo", "target", "depth"],
  lfo_clear_target: ["track", "lfo", "target"],
  audio_track_add: ["name"],
  clip_set_audio: ["track", "scene", "asset", "name"],
  clip_set_region: ["track", "scene", "start", "end"],
  clip_set_start: ["track", "scene", "frame"],
  clip_set_loop: ["track", "scene", "start", "end"],
  clip_set_loop_enabled: ["track", "scene", "enabled"],
  clip_set_sound: ["track", "scene", "param", "value"],
  clip_set_warp: ["track", "scene", "enabled"],
  clip_set_warp_tempo: ["track", "scene", "bpm"],
  clip_set_warp_bars: ["track", "scene", "bars"],
  clip_scale_warp: ["track", "scene", "by"],
  warp_marker_add: ["track", "scene", "frame", "beat"],
  warp_marker_move: ["track", "scene", "marker", "frame", "beat"],
  warp_marker_remove: ["track", "scene", "marker"],
  follow_set_seed: ["seed"],
  scene_add: ["name"],
  scene_insert: ["position", "name"],
  scene_rename: ["scene", "name"],
  scene_remove: ["scene"],
  scene_move: ["scene", "position"],
  scene_duplicate: ["scene"],
  scene_set_follow: ["scene", "count", "unit", "a", "chance_a", "b", "chance_b"],
  scene_clear_follow: ["scene"],
  scene_launch: ["scene"],
  clip_set: ["track", "scene", "name"],
  clip_clear: ["track", "scene"],
  clip_move: ["track", "scene", "to_track", "to_scene"],
  clip_copy: ["track", "scene", "to_track", "to_scene"],
  clip_duplicate: ["track", "scene"],
  clip_set_length: ["track", "scene", "beats"],
  note_add: ["track", "scene", "pitch", "start", "length", "velocity"],
  note_remove: ["track", "scene", "note"],
  note_move: ["track", "scene", "note", "pitch", "start"],
  note_set_length: ["track", "scene", "note", "length"],
  note_set_velocity: ["track", "scene", "note", "velocity"],
  notes_clear: ["track", "scene"],
  notes_move: ["track", "scene", "notes"],
  notes_stretch: ["track", "scene", "notes", "beats"],
  notes_velocity: ["track", "scene", "notes", "by"],
  notes_remove: ["track", "scene", "notes"],
  notes_copy: ["track", "scene", "notes"],
  notes_add: ["track", "scene", "notes"],
  notes_quantize: ["track", "scene", "notes", "grid"],
  clip_launch: ["track", "scene"],
  tempo_set: ["bpm"],
  asset_add: ["source"],
  asset_remove: ["asset"],
  asset_replace: ["asset", "source"],
  track_set_sample: ["track", "asset"],
  track_clear_sample: ["track"],
  pad_add: ["track", "note", "asset"],
  pad_remove: ["track", "pad"],
  pads_clear: ["track"],
  pad_rename: ["track", "pad", "name"],
  pad_set_keys: ["track", "pad", "note"],
  pad_set_sample: ["track", "pad", "asset"],
  pad_set_chain: ["track", "pad", "chain"],
  time_signature_set: ["numerator", "denominator"],
  loop_set: ["start", "end"],
  loop_set_enabled: ["enabled"],
  punch_set: ["start", "end"],
  punch_set_enabled: ["enabled"],
  metronome_set_enabled: ["enabled"],
  metronome_set_level: ["db"],
  count_in_set: ["bars"],
  transport_start: [],
  transport_stop: [],
  transport_toggle: [],
  transport_seek: ["position"],
  mapping_add: ["source", "target"],
  mapping_set_source: ["mapping", "source"],
  mapping_set_range: ["mapping", "from", "to"],
  mapping_remove: ["mapping"],
  undo: [],
  redo: [],
};

/** その名前の Command に、CLI の行があるか (ある = 上の表にある)。 */
export const hasCliLine = (command: string): boolean => Object.hasOwn(POSITIONALS, command);

const flag = (name: string, value: Parameters<typeof argument>[0]): string[] =>
  value === null ? [] : [`--${name}=${argument(value)}`];

/** デバイスを置く先のチェーン (`--chain 1.2`、外へ出すなら `--chain none`)。書いていなければ、いまのチェーンのまま: 引数ごとない。 */
export const chainWords = (chain: ChainPlace | undefined): string[] =>
  chain === undefined ? [] : ["--chain", chain === "none" ? chain : `${argument(chain.rack)}.${argument(chain.chain)}`];

/** パッドの強さの範囲と、名前。 */
function padWords({
  low = null,
  high = null,
  name,
}: {
  low?: number | null;
  high?: number | null;
  name?: string;
}): string[] {
  return [...flag("low", low), ...flag("high", high), ...(name === undefined ? [] : [`--name=${quote(name)}`])];
}

/** 名前で渡す引数 (`--length=4`)。書かなければ、省いたことになる。 */
export function flagWords(command: Command): string[] {
  if (command.type === "device_insert" || command.type === "device_move") return chainWords(command.chain);
  if (command.type === "pad_add" || command.type === "pad_set_keys") return padWords(command);
  if (command.type === "arrange_add") return flag("length", command.length);
  if (command.type === "arrange_move") return flag("to-track", command.to_track);
  if (command.type === "macro_map") return [...flag("from", command.from), ...flag("to", command.to)];
  if (command.type === "arrange_duplicate") return flag("at", command.at);
  if (command.type === "arrange_return") return command.now ? ["--now"] : [];
  if (command.type === "notes_quantize") return [`--amount=${command.amount}`, ...(command.ends ? ["--ends"] : [])];
  if (command.type === "notes_move" || command.type === "notes_copy")
    return [`--beats=${command.beats}`, `--pitch=${command.pitch}`];
  if (command.type === "placements_move" || command.type === "placements_copy")
    return [`--beats=${command.beats}`, `--tracks=${command.tracks}`];
  if (command.type !== "arrange_scene") return [];
  return [...flag("length", command.length), ...(command.rests ? ["--rests"] : [])];
}
