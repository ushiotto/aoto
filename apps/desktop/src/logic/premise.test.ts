// 依頼の種類ごとに、当てにしているものが送る直前にあれば送り、なければ (違うものになっていれば) 送らない。
import { expect, test } from "vitest";
import { bus, clip, FOLLOW, note, project, track, view } from "../test/fixtures";
import type { Mapping, Project, Track } from "../types";
import type { ScreenCommand } from "./action";
import { checkedRequest } from "./premise";

const RIFF = clip({ id: 50, notes: [note({ id: 60 })] });
const kick = track({ id: 10, output: 30, sends: [{ to: 20, level_db: 0, pre: false }], clips: [RIFF, null] });
const bass = track({ id: 11, clips: [null, null] });
const room = bus("return", { id: 20 });
const drums = bus("group", { id: 30 });
const asset = (sha256: string) => ({
  id: 70,
  source: { name: "a.wav", content: { bytes: 1, sha256 }, channels: 1, sample_rate: 48_000, frames: 1 },
});
const MAPPED: Mapping = {
  id: 90,
  source: { input: null, channel: 1, control: { cc: 1 } },
  target: { type: "send_level", track: 10, to: 20 },
  range: { from: -60, to: 0 },
};
const SEEN = project({ tracks: [kick, bass, room, drums], assets: [asset("a")], mappings: [MAPPED] });
const replaced = (one: Track, change: Partial<Track>): Track => ({ ...one, ...change });
const without = (id: number): Project => project({ tracks: SEEN.tracks.filter((one) => one.id !== id) });
const kickWith = (change: Partial<Track>): Project => project({ tracks: [replaced(kick, change), bass, room, drums] });

const sent = (now: Project, ...commands: ScreenCommand[]) =>
  checkedRequest(commands, view({ project: SEEN }), view({ project: now, revision: 7 }), "g") !== null;

const KICK = { track: { id: 10 } };
const EQ = { ...KICK, device: { id: 1001 } };
const SLOT = { ...KICK, scene: { id: 1 } };
const CLIP = { ...KICK, scene: { clip: 50 } };
const NOTE = { ...CLIP, note: { id: 60 } };
const SEND = { ...KICK, to: { id: 20 } };

const ON_TRACK: ScreenCommand[] = [
  { type: "track_remove", ...KICK },
  { type: "track_rename", ...KICK, name: "x" },
  { type: "track_set_mix", ...KICK, param: "pan", value: 0 },
  { type: "track_set_mute", ...KICK, muted: true },
  { type: "track_set_solo", ...KICK, soloed: true },
  { type: "track_set_arm", ...KICK, armed: true },
  { type: "track_stop", ...KICK },
  { type: "track_stop_now", ...KICK },
  { type: "track_set_output", ...KICK, group: null },
  { type: "device_insert", ...KICK, position: 1, kind: "eq" },
  { type: "track_clear_sample", ...KICK },
  { type: "track_set_sample", ...KICK, asset: { id: 70 } },
];
const ON_SAMPLE: ScreenCommand[] = [{ type: "track_set_sample", ...KICK, asset: { id: 70 } }];
const ON_SEND: ScreenCommand[] = [
  { type: "send_set", ...SEND, level_db: -3 },
  { type: "send_set_pre", ...SEND, pre: true },
  { type: "send_remove", ...SEND },
];
const ON_DEVICE: ScreenCommand[] = [
  { type: "device_remove", ...EQ },
  { type: "device_move", ...EQ, position: 2 },
  { type: "device_set_bypass", ...EQ, bypassed: true },
  { type: "device_set_param", ...EQ, param: "gain_db", value: 0 },
];
const ON_CLIP: ScreenCommand[] = [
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
];
const ON_NOTE: ScreenCommand[] = [
  { type: "note_remove", ...NOTE },
  { type: "note_move", ...NOTE, pitch: 60, start: 0 },
  { type: "note_set_length", ...NOTE, length: 1 },
  { type: "note_set_velocity", ...NOTE, velocity: 1 },
];

/** 対象のある操作と、その対象だけが変わった中身。 */
const CASES: [string, ScreenCommand[], Project][] = [
  ["the track", [...ON_TRACK, ...ON_SEND, ...ON_DEVICE, ...ON_CLIP, ...ON_NOTE], without(10)],
  ["the send", ON_SEND, kickWith({ sends: [] })],
  ["the return", [{ type: "send_set", ...SEND, level_db: 0 }], without(20)],
  ["the group", [{ type: "track_set_output", ...KICK, group: { id: 30 } }], without(30)],
  ["the audio file", ON_SAMPLE, { ...SEEN, assets: [] }],
  ["the content of the audio file", ON_SAMPLE, { ...SEEN, assets: [asset("b")] }],
  ["the device", ON_DEVICE, kickWith({ devices: [] })],
  ["the clip", [...ON_CLIP, ...ON_NOTE], kickWith({ clips: [clip({ id: 51 }), null] })],
  ["the note", ON_NOTE, kickWith({ clips: [clip({ id: 50, notes: [] }), null] })],
  ["the scene", [{ type: "scene_launch", scene: { id: 1 } }], project({ scenes: [] })],
];

test.each(CASES)("a request about %s is not sent once that is gone or another", (_, commands, now) => {
  for (const command of commands) {
    expect(sent(SEEN, command), `${command.type} as seen`).toBe(true);
    expect(sent(now, command), command.type).toBe(false);
  }
});

test("a mapping is changed or removed only while it is there, and added only while its target is", () => {
  const mapping = { id: 90 };
  const { source } = MAPPED;
  for (const command of [
    { type: "mapping_set_source", mapping, source },
    { type: "mapping_set_range", mapping, from: 0, to: -60 },
    { type: "mapping_remove", mapping },
  ] as const) {
    expect(sent(SEEN, command), `${command.type} as seen`).toBe(true);
    expect(sent(project({ tracks: SEEN.tracks }), command), command.type).toBe(false);
  }
  const add: ScreenCommand = { type: "mapping_add", source, target: { type: "send_level", ...SEND } };
  expect(sent(SEEN, add)).toBe(true);
  expect(sent(kickWith({ sends: [] }), add)).toBe(false);
});

test("a group is removed only with the members that were seen, one by one", () => {
  const remove: ScreenCommand = { type: "track_remove", track: { id: 30 } };
  expect(sent(SEEN, remove)).toBe(true);
  expect(sent(project({ tracks: [kick, replaced(bass, { output: 30 }), room, drums] }), remove)).toBe(false);
  const swapped = [replaced(kick, { output: null }), replaced(bass, { output: 30 }), room, drums];
  expect(sent(project({ tracks: swapped }), remove)).toBe(false);
  expect(sent(project({ tracks: SEEN.tracks.toReversed() }), remove)).toBe(true);
});

test("a send seen as missing is set only while it is missing", () => {
  const add: ScreenCommand = { type: "send_set", track: { id: 11 }, to: { id: 20 }, level_db: 0 };
  expect(sent(SEEN, add)).toBe(true);
  const added = [kick, replaced(bass, { sends: [{ to: 20, level_db: -40, pre: true }] }), room, drums];
  expect(sent(project({ tracks: added }), add)).toBe(false);
});

test("requests sent together go only if all of them hold, and carry the revision they were checked against", () => {
  const gone = kickWith({ sends: [] });
  const undo: ScreenCommand = { type: "undo" };
  expect(sent(gone, undo)).toBe(true);
  expect(sent(gone, undo, { type: "send_remove", ...SEND })).toBe(false);
  const request = checkedRequest([undo], view(), view({ revision: 7 }), "g");
  expect(request).toMatchObject({ op: "dispatch", expected_revision: 7, gesture: "g" });
});
