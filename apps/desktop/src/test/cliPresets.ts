// プリセットと、音のフォルダの依頼の例 (src/test/cliExamples.ts の続き)。
import { BOUNCES } from "./cliBounces";
import type { Request } from "../types";

const SEEN = { expected_document: "9f3c2a1b00e4d571.0", expected_revision: 12 } as const;

const SOUND = { click: false, sample_rate: 48000, format: "f32" } as const;

/** 書き出し。 */
const EXPORTS: Request[] = [
  {
    op: "export",
    order: {
      out: "/Volumes/Mixes/a b.wav",
      what: { type: "song", from: 16, to: { bar: 9, beat: 1, tick: 0 } },
      tail: { type: "seconds", seconds: 2.5 },
      ...SOUND,
    },
  },
  {
    op: "export",
    order: {
      out: "/Volumes/Mixes/song.wav",
      what: { type: "song" },
      tail: { type: "silent", limit: 60 },
      ...SOUND,
    },
  },
  { op: "export", order: { out: "/Volumes/Mixes/-now.wav", what: { type: "playing", bars: 4 }, ...SOUND } },
  {
    op: "export",
    order: {
      out: "/Volumes/Mixes/drop.wav",
      what: {
        type: "launched",
        scene: { id: 7 },
        clips: [
          { track: 1, scene: 2 },
          { track: { id: 3 }, scene: { id: 9 } },
        ],
        bars: 0.5,
      },
      click: true,
      seed: 12,
      sample_rate: 44100,
      format: "i24",
    },
  },
];

export const PRESETS: Request[] = [
  ...EXPORTS,
  ...BOUNCES,
  { op: "preset_save", name: "Acid, slow", track: 3 },
  {
    op: "preset_save",
    name: "-dash",
    track: "master",
    device: { id: 12 },
    overwrite: "00000000000000000000000000000abc",
    ...SEEN,
  },
  { op: "preset_save", name: "Push", track: { id: 10 }, rack: { id: 70 }, ...SEEN },
  { op: "preset_list" },
  { op: "preset_load", name: "factory:Wide Room", track: { id: 90 }, position: 2, ...SEEN },
  { op: "preset_load", name: "Bass", track: 1, replaces: 3 },
  { op: "preset_load", name: "Push", track: { id: 10 }, replaces_rack: { id: 70 }, ...SEEN },
  { op: "preset_load", name: "Push", track: "master", chain: "none" },
  { op: "preset_load", name: "Bass", track: 1, chain: { rack: 1, chain: { id: 31 } } },
  { op: "preset_load", name: "Bass", track: 1, position: 2, chain: "none" },
  { op: "preset_rename", from: "Bass", seen: "0123456789abcdef0123456789abcdef", to: "低音 1", ...SEEN },
  { op: "preset_delete", name: "A  B", seen: "0123456789abcdef0123456789abcdef", ...SEEN },
  { op: "library_set", folder: "/Volumes/Sound disk/aoto", ...SEEN },
  { op: "library_set", folder: null },
  { op: "keys" },
  { op: "keys_set", operation: "save", keys: ["cmd+shift+b", "+"], ...SEEN },
  { op: "keys_set", operation: "save", keys: ["-", "cmd+?"], take: true },
  { op: "keys_set", operation: "save", keys: [], ...SEEN },
  { op: "keys_reset", operation: "save", take: true, ...SEEN },
  { op: "keys_reset", operation: null },
  { op: "sound_folders" },
  { op: "sound_folder_add", path: "/Volumes/Sound disk/Drums", ...SEEN },
  { op: "sound_folder_remove", path: "/Volumes/Sound disk/Drums" },
  { op: "sound_folder_remove", path: "/Volumes/音\n'\u202Egnp\\" },
  { op: "sound_scan", ...SEEN },
  { op: "sound_search", words: "" },
  { op: "sound_search", words: "-deep  キック", min_seconds: 0.5, max_seconds: 2, limit: 20 },
  { op: "sound_search", words: "hat", sample_rate: 44100, channels: 2, after: "20-0123456789abcdef0123456789abcdef" },
  { op: "sound_outline", path: "/Volumes/Sound disk/Drums/Kick 1.wav", seen: "0123456789abcdef0123456789abcdef" },
  { op: "sound_tempo", path: "/Volumes/Sound disk/Drums/Loop 174bpm.wav", seen: "0123456789abcdef0123456789abcdef" },
  {
    op: "sound_play",
    path: "/Volumes/Sound disk/Drums/Kick 1.wav",
    seen: "0123456789abcdef0123456789abcdef",
    over: false,
  },
  { op: "sound_play", path: "/Volumes/Sound disk/Drums/-Kick 2.wav", over: true },
  { op: "sound_stop" },
  { op: "meter_reset" },
  { op: "sound_play_set", level_db: -20 },
  { op: "sound_play_set", level_db: 0, on_choosing: true, follow_tempo: true },
  { op: "asset_import", path: "/Volumes/Sound disk/Drums/Kick 1.wav", seen: "0123456789abcdef0123456789abcdef" },
  { op: "asset_import", path: "/tmp/hat.wav", into: { type: "pad", track: { id: 7 }, pad: { id: 9 } }, ...SEEN },
  { op: "asset_import", path: "/tmp/-hat.wav", into: { type: "new_pad", track: 2, note: 0 } },
  { op: "pad_play", track: { id: 7 }, pad: { id: 9 }, velocity: 100, ...SEEN },
  { op: "pad_play", track: 2, pad: 64, velocity: 1 },
];
