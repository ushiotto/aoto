// 依頼の種類ごとに、当てにしているものが送る直前にあれば送り、なければ (違うものになっていれば) 送らない。
import { expect, test } from "vitest";
import { samplerDevice } from "../test/samplerFixture";
import type { Source } from "./sampler";
import { bus, clip, FOLLOW, note, project, track, view } from "../test/fixtures";
import type { Project, Track } from "../types";
import type { SentCommand } from "./action";
import { checkedRequest, objection, stated, type Aim } from "./premise";
import { summariesOf } from "../test/summary";

const RIFF = clip({ id: 50, notes: [note({ id: 60 })] });
const kick = track({ id: 10, output: 30, sends: [{ to: 20, level_db: 0, pre: false }], clips: [RIFF, null] });
const bass = track({ id: 11, clips: [null, null] });
const room = bus("return", { id: 20 });
const drums = bus("group", { id: 30 });
const asset = (sha256: string) => ({
  id: 70,
  source: { name: "a.wav", content: { bytes: 1, sha256 }, channels: 1, sample_rate: 48_000, frames: 1 },
});
const SEEN = project({ tracks: [kick, bass, room, drums], assets: [asset("a")] });
const replaced = (one: Track, change: Partial<Track>): Track => ({ ...one, ...change });
const without = (id: number): Project => project({ tracks: SEEN.tracks.filter((one) => one.id !== id) });
const kickWith = (change: Partial<Track>): Project => project({ tracks: [replaced(kick, change), bass, room, drums] });

const sent = (now: Project, ...commands: SentCommand[]) =>
  checkedRequest(commands, view({ project: SEEN }), view({ project: now, revision: 7 }), "g") !== null;

const KICK = { track: { id: 10 } };
const EQ = { ...KICK, device: { id: 1001 } };
const SLOT = { ...KICK, scene: { id: 1 } };
const CLIP = { ...KICK, scene: { clip: 50 } };
const NOTE = { ...CLIP, note: { id: 60 } };
const SEND = { ...KICK, to: { id: 20 } };

const TO = { to_track: { id: 11 }, to_scene: { id: 2 } };

const ON_TRACK: SentCommand[] = [
  { type: "track_remove", ...KICK },
  { type: "track_rename", ...KICK, name: "x" },
  { type: "track_set_mix", ...KICK, param: "pan", value: 0 },
  { type: "track_set_mute", ...KICK, muted: true },
  { type: "track_set_solo", ...KICK, soloed: true },
  { type: "track_set_arm", ...KICK, armed: true },
  { type: "track_set_monitor", ...KICK, monitor: "auto" },
  { type: "track_stop", ...KICK },
  { type: "track_stop_now", ...KICK },
  { type: "track_set_output", ...KICK, group: null },
  { type: "device_insert", ...KICK, position: 1, kind: "eq" },
];
const ON_SEND: SentCommand[] = [
  { type: "send_set", ...SEND, level_db: -3 },
  { type: "send_set_pre", ...SEND, pre: true },
  { type: "send_remove", ...SEND },
];
const ON_DEVICE: SentCommand[] = [
  { type: "device_remove", ...EQ },
  { type: "device_move", ...EQ, position: 2 },
  { type: "device_set_bypass", ...EQ, bypassed: true },
  { type: "device_set_key", ...EQ, source: null },
  { type: "device_set_param", ...EQ, param: "gain_db", value: 0 },
];
const ON_CLIP: SentCommand[] = [
  { type: "clip_set", ...SLOT, name: "x" },
  { type: "clip_clear", ...CLIP },
  { type: "clip_set_length", ...CLIP, beats: 4 },
  { type: "clip_launch", ...CLIP },
  { type: "clip_launch", ...SLOT },
  { type: "clip_set_launch_mode", ...CLIP, mode: "trigger" },
  { type: "clip_set_launch_quantize", ...CLIP, quantize: null },
  { type: "clip_set_follow", ...CLIP, ...FOLLOW, a: { type: "next" }, b: { type: "stop" } },
  { type: "clip_clear_follow", ...CLIP },
  { type: "note_add", ...CLIP, pitch: 60, start: 0, length: 1, velocity: 100 },
  { type: "notes_clear", ...CLIP },
  { type: "clip_move", ...CLIP, ...TO },
  { type: "clip_copy", ...CLIP, ...TO },
  { type: "clip_duplicate", ...CLIP },
  { type: "arrange_add", ...CLIP, start: 0, length: null },
];
const ON_NOTE: SentCommand[] = [
  { type: "note_remove", ...NOTE },
  { type: "note_move", ...NOTE, pitch: 60, start: 0 },
  { type: "note_set_length", ...NOTE, length: 1 },
  { type: "note_set_velocity", ...NOTE, velocity: 1 },
];

/** 対象のある操作と、その対象だけが変わった中身。 */
const CASES: [string, SentCommand[], Project][] = [
  ["the track", [...ON_TRACK, ...ON_SEND, ...ON_DEVICE, ...ON_CLIP, ...ON_NOTE], without(10)],
  ["the send", ON_SEND, kickWith({ sends: [] })],
  ["the return", [{ type: "send_set", ...SEND, level_db: 0 }], without(20)],
  ["the group", [{ type: "track_set_output", ...KICK, group: { id: 30 } }], without(30)],
  ["the key", [{ type: "device_set_key", ...EQ, source: { id: 11 } }], without(11)],
  ["the device", ON_DEVICE, kickWith({ devices: [] })],
  ["the clip", [...ON_CLIP, ...ON_NOTE], kickWith({ clips: summariesOf([clip({ id: 51 }), null]) })],
  ["the note", ON_NOTE, kickWith({ clips: summariesOf([clip({ id: 50, notes: [] }), null]) })],
  ["the scene", [{ type: "scene_launch", scene: { id: 1 } }], project({ scenes: [] })],
];

test.each(CASES)("a request about %s is not sent once that is gone or another", (_, commands, now) => {
  for (const command of commands) {
    expect(sent(SEEN, command), `${command.type} as seen`).toBe(true);
    expect(sent(now, command), command.type).toBe(false);
  }
});

test("a group is removed only with the members that were seen, one by one", () => {
  const remove: SentCommand = { type: "track_remove", track: { id: 30 } };
  expect(sent(SEEN, remove)).toBe(true);
  expect(sent(project({ tracks: [kick, replaced(bass, { output: 30 }), room, drums] }), remove)).toBe(false);
  const swapped = [replaced(kick, { output: null }), replaced(bass, { output: 30 }), room, drums];
  expect(sent(project({ tracks: swapped }), remove)).toBe(false);
  expect(sent(project({ tracks: SEEN.tracks.toReversed() }), remove)).toBe(true);
});

test("a send seen as missing is set only while it is missing", () => {
  const add: SentCommand = { type: "send_set", track: { id: 11 }, to: { id: 20 }, level_db: 0 };
  expect(sent(SEEN, add)).toBe(true);
  const added = [kick, replaced(bass, { sends: [{ to: 20, level_db: -40, pre: true }] }), room, drums];
  expect(sent(project({ tracks: added }), add)).toBe(false);
});

test("requests sent together go only if all of them hold, and carry the revision they were checked against", () => {
  const gone = kickWith({ sends: [] });
  const undo: SentCommand = { type: "undo" };
  expect(sent(gone, undo)).toBe(true);
  expect(sent(gone, undo, { type: "send_remove", ...SEND })).toBe(false);
  const request = checkedRequest([undo], view(), view({ revision: 7 }), "g");
  expect(request).toMatchObject({ op: "dispatch", expected_revision: 7, gesture: "g" });
});

/** 音 `sample` (アセット 70 の中身は `content`) を鳴らすサンプラー。 */
const playing = (sample: number | null, content = "a", device: Partial<Source> = {}): Project => ({
  ...project({ tracks: [track({ id: 10, devices: [samplerDevice(sample, device)] })] }),
  // 71 は、70 と同じ中身。
  assets: [asset(content), { ...asset("a"), id: 71 }],
});
const goes = (now: Project, command: SentCommand) =>
  checkedRequest([command], view({ project: playing(70) }), view({ project: now, revision: 7 })) !== null;

test("a place in a sound, and taking the sound off, need the sound that was seen", () => {
  const set = { type: "device_set_param", track: { id: 10 }, device: { id: 1001 }, value: 0.5 } as const;
  const places: SentCommand[] = [
    { ...set, param: "smp_start" },
    { ...set, param: "smp_end" },
    { ...set, param: "smp_loop_start" },
    { ...set, param: "smp_loop_end" },
    { ...set, param: "smp_loop_fade_ms" },
    { type: "track_clear_sample", track: { id: 10 } },
  ];
  for (const command of places) {
    expect(goes(playing(70), command)).toBe(true);
    // 別の音 (中身は同じ) を選んだ、同じアセットの中身が替わった、外した、ほかの音源になった。
    const others = [playing(71), playing(70, "b"), playing(null), playing(70, "a", { instrument: "saw" })];
    for (const now of others) expect(goes(now, command)).toBe(false);
  }
  // 音によらない値は、音が替わっても送る。
  expect(goes(playing(71), { ...set, param: "smp_gain_db" })).toBe(true);
});

test("a sound is chosen only for the sampler that was seen, while it is one, and only the file that was seen", () => {
  const choose: SentCommand = { type: "track_set_sample", track: { id: 10 }, asset: { id: 70 } };
  expect(goes(playing(71), choose)).toBe(true);
  expect(goes(playing(70, "a", { instrument: "saw" }), choose)).toBe(false);
  expect(goes(playing(70, "a", { id: 1009 }), choose)).toBe(false);
  expect(goes(playing(70, "b"), choose)).toBe(false);
  expect(goes({ ...playing(70), assets: [] }, choose)).toBe(false);
  expect(goes({ ...playing(70), tracks: [] }, choose)).toBe(false);
});

const JOURNAL = "00000000000000c1.0";
const LEFT = {
  journal: JOURNAL,
  path: null,
  bytes: 1,
  modified_ms: 0,
  current: false,
} as const;
const FILES = view({ project: playing(70), recovery: [LEFT] });
const ON_DOCUMENT: Aim[] = [
  { op: "new" },
  { op: "open" },
  { op: "save" },
  { op: "quit", discard: false },
  { op: "recover", journal: JOURNAL },
  { op: "recovery_discard", journal: JOURNAL },
  { op: "asset_import" },
  { op: "asset_locate", asset: { id: 70 } },
  { op: "asset_verify" },
  { op: "asset_unused" },
  { op: "asset_purge" },
  { op: "asset_restore" },
  { op: "asset_collect", folder: "/tmp" },
  { op: "take_discard", take: JOURNAL },
  { op: "preset_save", name: "Bass", track: 1 },
  { op: "preset_load", name: "Bass", track: 1 },
  { op: "preset_rename", seen: "a1", from: "Bass", to: "Low" },
  { op: "preset_delete", seen: "a1", name: "Bass" },
  { op: "library_set", folder: null },
  { op: "bounce", order: { track: { id: 7 }, what: { type: "song" }, replace: false } },
];

test.each(ON_DOCUMENT)("$op is about the document that was seen, not about a copy with the same names", (aim) => {
  expect(objection(aim, FILES, { ...FILES, revision: 9 })).toBeNull();
  expect(objection(aim, FILES, { ...FILES, document: "00000000000000a1.7" })).toContain("別の文書");
});

test("a file request also needs its target: the same content under the same number, the work still left", () => {
  const locate: Aim = { op: "asset_locate", asset: { id: 70 } };
  expect(objection(locate, FILES, { ...FILES, project: playing(70, "b") })).toContain("別の中身");
  expect(objection(locate, FILES, { ...FILES, project: { ...playing(70), assets: [] } })).toContain("別の中身");
  // 番号では、何を見ていたかが分からない。
  expect(objection({ op: "asset_locate", asset: 1 }, FILES, FILES)).not.toBeNull();
  const { recovery: _, ...none } = FILES;
  for (const op of ["recover", "recovery_discard"] as const) {
    expect(objection({ op, journal: JOURNAL }, FILES, none)).toContain("残っていません");
    expect(objection({ op, journal: JOURNAL }, none, FILES)).toContain("残っていません");
  }
});

test("only a request whose premises hold can be sent as stated", () => {
  const request = { op: "asset_import", path: "/tmp/a.wav" } as const;
  expect(stated(request, FILES, FILES)).toBe(request);
  expect(stated(request, FILES, { ...FILES, document: "00000000000000a1.7" })).toBeNull();
});
