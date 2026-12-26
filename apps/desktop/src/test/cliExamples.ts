// 画面の下に出る行の例のうち、文書の操作 (読む・新規・開く・保存・前の起動の作業)。src/logic/cli.test.ts が、
// Command の例と合わせて crates/aoto-cli/fixtures/gui-cli-lines.json に書き出す。
import type { ScreenTarget } from "../logic/mapTargets";
import type { AssetSource, Command, Request } from "../types";

/** 断られた保存で、ディスクにあった版の指紋。 */
const FOUND = { bytes: 1234, sha256: "0123456789abcdef".repeat(4) };
/** 画面が見ていた文書と revision。画面からの依頼には、必ず両方が付く (src/logic/request.ts)。 */
export const SEEN = { expected_document: "9f3c2a1b00e4d571.2", expected_revision: 12 };

/** 画面から選べる、割り当ての先の種類のすべて。 */
const LEARNED: readonly ScreenTarget[] = [
  { type: "device_param", track: { id: 7 }, device: { id: 12 }, param: "cutoff_hz" },
  { type: "device_param", track: "master", device: { id: 12 }, param: "lim_ceiling_db" },
  { type: "track_mix", track: { id: 7 }, param: "pan" },
  { type: "send_level", track: { id: 7 }, to: { id: 9 } },
  { type: "master_volume" },
  { type: "clip_launch", track: { id: 7 }, scene: { id: 3 } },
  { type: "scene_launch", scene: { id: 3 } },
  { type: "track_stop", track: { id: 7 } },
  { type: "play_stop" },
  { type: "transport_start" },
  { type: "transport_stop" },
  { type: "track_arm", track: { id: 7 } },
  { type: "track_mute", track: { id: 7 } },
  { type: "track_solo", track: { id: 7 } },
];

export const FILE_EXAMPLES: Request[] = [
  { op: "show" },
  { op: "new" },
  { op: "open", path: "/Users/me/song.aoto" },
  { op: "open", path: '/Users/me/my song\'s "final" mix.aoto' },
  { op: "save", path: null },
  { op: "save", path: "/tmp/-draft/ベース.aoto" },
  // 画面からの新規・開く・保存: 確かめたときの文書と revision が付く。
  { op: "new", ...SEEN },
  { op: "open", path: "/Users/me/my song.aoto", ...SEEN },
  { op: "save", path: "/Users/me/song.aoto", ...SEEN },
  { op: "save", path: "/tmp/-draft/ベース.aoto", expected_document: "00000000000000a1.0", expected_revision: 0 },
  { op: "new", expected_document: "9f3c2a1b00e4d571.18446744073709551615" },
  // 断られた保存を、ディスクにあった版を確かめたうえで、もう 1 度 (置き換える版の指紋が付く)。
  { op: "save", path: "/Users/me/song.aoto", overwrite: FOUND, ...SEEN },
  { op: "save", path: "/tmp/-draft/ベース.aoto", overwrite: FOUND },
  { op: "save", path: null, overwrite: { bytes: 0, sha256: "0".repeat(64) } },
  // 前の起動が残した、保存していない作業 (CLI だけ。画面の外から来たものを、画面の下に出す)。
  { op: "recover", journal: "9f3c2a1b00e4d571.2" },
  { op: "recover", journal: "9f3c2a1b00e4d571.2", force: true },
  { op: "recovery_discard", journal: "9f3c2a1b00e4d571.2" },
  // 音声ファイル。
  { op: "asset_import", path: "/tmp/my kick.wav", ...SEEN },
  { op: "asset_locate", asset: 1, path: "/tmp/-kick.wav" },
  { op: "asset_locate", asset: { id: 40 }, path: "/tmp/kick.wav", replace: true, ...SEEN },
  { op: "asset_verify" },
  { op: "asset_unused" },
  { op: "sample_outline", asset: 2 },
  { op: "sample_outline", asset: { id: 40 } },
  // 仕事 (音声ファイルの取り込みなど) の様子と、やめること。
  { op: "job_status", job: "9f3c2a1b00e4d571.2" },
  { op: "job_cancel" },
  { op: "job_cancel", job: "9f3c2a1b00e4d571.2" },
  { op: "asset_purge", ...SEEN },
  { op: "asset_restore", ...SEEN },
  { op: "asset_restore", folder: "quarantine-2026-12-25" },
  { op: "asset_collect", folder: "/tmp/old song.aoto.assets", ...SEEN },
  // MIDI の入力 (CoreMIDI の ID は、負の数のことがある)。
  { op: "midi_status" },
  { op: "midi_set", inputs: "all" },
  { op: "midi_set", inputs: { only: [] } },
  { op: "midi_set", inputs: { only: ["-1287654", "92"] } },
  { op: "midi_send", bytes: [0x90, 0x3c, 0x64] },
  { op: "midi_send", bytes: [0x80, 60, 0] },
  // MIDI の割り当てを覚えさせる。先の書き方のすべて。
  ...LEARNED.map((target): Request => ({ op: "midi_learn", target, expected_document: SEEN.expected_document })),
  { op: "midi_learn", target: { type: "clip_launch", track: 1, scene: 2 } },
  { op: "midi_learn", target: { type: "master_volume" }, ...SEEN },
  { op: "midi_learn", target: null },
  { op: "midi_learn", target: null, only: 3, expected_document: SEEN.expected_document },
  // 終える: 保存していない変更を捨てるのは、`--discard` を付けたときだけ。画面からは、前提が付く。
  { op: "quit", discard: false },
  { op: "quit", discard: true },
  { op: "quit", discard: false, ...SEEN },
  { op: "quit", discard: true, ...SEEN },
];

/** 音の行き先 (CLI だけ。画面の外から来たものを、画面の下に出す)。 */
export const ROUTING_EXAMPLES: Command[] = [
  { type: "return_add", name: "Room" },
  { type: "group_add", name: "Drum bus" },
  { type: "track_set_output", track: 1, group: 3 },
  { type: "track_set_output", track: { id: 7 }, group: { id: 9 } },
  { type: "track_set_output", track: 1, group: null },
  { type: "send_set", track: 1, to: 4, level_db: -6.5 },
  { type: "send_set", track: { id: 7 }, to: { id: 9 }, level_db: 0 },
  { type: "send_set_pre", track: 1, to: 4, pre: true },
  { type: "send_remove", track: { id: 7 }, to: 4 },
];

/** 停止と、起動の設定 (曲のものと、クリップのもの)。 */
export const LAUNCH_EXAMPLES: Command[] = [
  { type: "track_stop_now", track: { id: 7 } },
  // 起動の設定。
  { type: "launch_set_quantize", quantize: "two_bars" },
  { type: "launch_set_empty_slots", empty_slots: "leave" },
  { type: "clip_set_launch_mode", track: 1, scene: { clip: 9 }, mode: "toggle" },
  { type: "clip_set_launch_quantize", track: { id: 7 }, scene: { clip: 9 }, quantize: "quarter" },
  { type: "clip_set_launch_quantize", track: 1, scene: 2, quantize: null },
  // フォローアクション。することは、名前か、クリップの指し方。
  {
    type: "clip_set_follow",
    track: { id: 7 },
    scene: { clip: 9 },
    count: 4,
    unit: "loops",
    a: { type: "clip", clip: { clip: 12 } },
    chance_a: 70,
    b: { type: "previous" },
    chance_b: 30,
  },
  {
    type: "clip_set_follow",
    track: 1,
    scene: 2,
    count: 1,
    unit: "bars",
    a: { type: "clip", clip: 3 },
    chance_a: 0,
    b: { type: "clip", clip: { id: 5 } },
    chance_b: 1,
  },
  { type: "clip_clear_follow", track: { id: 7 }, scene: { clip: 9 } },
  { type: "follow_set_seed", seed: 7 },
];

/** オーディオクリップ (CLI だけ。画面の外から来たものを、画面の下に出す)。 */
export const CLIP_EXAMPLES: Command[] = [
  { type: "audio_track_add", name: "Loops" },
  { type: "clip_set_audio", track: { id: 7 }, scene: { id: 9 }, asset: { id: 40 }, name: null },
  { type: "clip_set_audio", track: 1, scene: 2, asset: 3, name: "-Break 1" },
  { type: "clip_set_region", track: { id: 7 }, scene: { clip: 9 }, start: 0, end: 48000 },
  { type: "clip_set_start", track: 1, scene: { clip: 9 }, frame: 1200 },
  { type: "clip_set_loop", track: 1, scene: 2, start: 100, end: 24000 },
  { type: "clip_set_loop_enabled", track: 1, scene: { clip: 9 }, enabled: true },
  { type: "clip_set_sound", track: { id: 7 }, scene: { clip: 9 }, param: "transpose", value: -12.5 },
  { type: "clip_set_sound", track: 1, scene: 2, param: "fade_in_ms", value: 3.5 },
];

/** トランスポートの Command の例 (src/logic/cli.test.ts の COMMANDS に入る)。 */
export const TRANSPORT_EXAMPLES: Command[] = [
  // トランスポート。位置は、拍か、小節:拍:tick。負の音量は `--` のうしろ。
  { type: "time_signature_set", numerator: 7, denominator: 8 },
  { type: "loop_set", start: { bar: 2, beat: 1, tick: 0 }, end: { bar: 4, beat: 3, tick: 120 } },
  { type: "loop_set", start: 0, end: 9.5 },
  { type: "loop_set_enabled", enabled: true },
  { type: "loop_set_enabled", enabled: false },
  { type: "punch_set", start: 1.5, end: { bar: 3, beat: 1, tick: 0 } },
  { type: "punch_set_enabled", enabled: true },
  { type: "metronome_set_enabled", enabled: true },
  { type: "metronome_set_level", db: -6.5 },
  { type: "metronome_set_level", db: 3 },
  { type: "count_in_set", bars: 2 },
  { type: "transport_start" },
  { type: "transport_stop" },
  { type: "transport_toggle" },
  { type: "transport_seek", position: { bar: 3, beat: 2, tick: 0 } },
  { type: "transport_seek", position: 12.25 },
];

const KICK: AssetSource = {
  name: "my kick.wav",
  content: { bytes: 144, sha256: "0123456789abcdef".repeat(4) },
  channels: 1,
  sample_rate: 48000,
  frames: 50,
};

/** 音声ファイルのコマンド (CLI だけ)。 */
export const ASSET_COMMANDS: Command[] = [
  { type: "track_set_sample", track: 1, asset: 2 },
  { type: "track_set_sample", track: { id: 7 }, asset: { id: 40 } },
  { type: "track_clear_sample", track: { id: 7 } },
  { type: "asset_add", source: KICK },
  { type: "asset_replace", asset: { id: 40 }, source: { ...KICK, name: "-my kick.wav" } },
  { type: "asset_remove", asset: 1 },
];

/** MIDI の割り当て。入力の ID は、負の数のことがある。 */
export const MAPPING_EXAMPLES: Command[] = [
  {
    type: "mapping_add",
    source: { input: null, channel: 1, control: { cc: 74 } },
    target: { type: "device_param", track: 1, device: 4, param: "cutoff_hz" },
  },
  {
    type: "mapping_add",
    source: { input: "-1287654", channel: 10, control: { note: 36 } },
    target: { type: "clip_launch", track: { id: 7 }, scene: { id: 3 } },
  },
  { type: "mapping_set_source", mapping: { id: 90 }, source: { input: "92", channel: 16, control: { cc: 1 } } },
  { type: "mapping_set_range", mapping: { id: 90 }, from: -12, to: 6 },
  { type: "mapping_set_range", mapping: 1, from: 8000, to: 100.5 },
  { type: "mapping_remove", mapping: { id: 90 } },
];

/** デバイスの並び (CLI だけ。画面の外から来たものを、画面の下に出す)。種類のすべて。 */
export const DEVICE_CHAIN_EXAMPLES: Command[] = [
  { type: "device_insert", track: 1, position: 2, kind: "drive" },
  { type: "device_insert", track: 1, position: 3, kind: "crush" },
  { type: "device_insert", track: { id: 7 }, position: 6, kind: "filter" },
  { type: "device_insert", track: 2, position: 2, kind: "gain" },
  { type: "device_insert", track: 2, position: 1, kind: "instrument" },
  { type: "device_remove", track: 1, device: 3 },
  { type: "device_remove", track: 1, device: { id: 21 } },
  { type: "device_move", track: 1, device: 5, position: 2 },
  { type: "device_move", track: 1, device: { id: 21 }, position: 6 },
  { type: "device_insert", track: 1, position: 2, kind: "compressor" },
  { type: "device_insert", track: 2, position: 2, kind: "limiter" },
  { type: "device_insert", track: 1, position: 1, kind: "scale" },
  { type: "device_insert", track: { id: 7 }, position: 1, kind: "chord" },
  { type: "device_insert", track: 2, position: 2, kind: "arpeggiator" },
  { type: "device_set_param", track: 1, device: 1, param: "scale_root", value: "f#" },
  { type: "device_set_param", track: 1, device: 1, param: "scale_transpose", value: -12 },
  { type: "device_set_param", track: { id: 7 }, device: { id: 21 }, param: "arp_rate", value: "1/16t" },
  { type: "device_insert", track: "master", position: 1, kind: "limiter" },
  { type: "device_set_param", track: "master", device: 1, param: "lim_ceiling_db", value: -1 },
  { type: "device_set_key", track: { id: 7 }, device: { id: 21 }, source: { id: 9 } },
  { type: "device_set_key", track: 1, device: 2, source: 3 },
  { type: "device_set_key", track: 1, device: 2, source: null },
  { type: "device_set_bypass", track: 1, device: 4, bypassed: true },
  { type: "device_set_bypass", track: 1, device: { id: 21 }, bypassed: false },
];

/** 種類ごとに分けた例を、CLI の行を確かめる順に並べたもの。 */
export const GROUPED_EXAMPLES: Command[] = [
  ...ROUTING_EXAMPLES,
  ...LAUNCH_EXAMPLES,
  ...CLIP_EXAMPLES,
  ...TRANSPORT_EXAMPLES,
];
