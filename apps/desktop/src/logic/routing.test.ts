import { expect, test } from "vitest";
import { MIX_PARAMETERS } from "../parameters";
import { bus, project, track, view } from "../test/fixtures";
import type { RefusedRoutes } from "../types";
import {
  addGroup,
  addReturn,
  addRefusal,
  addSend,
  feedsOf,
  flowOf,
  groupsAround,
  keyOf,
  keyTargets,
  labelsOf,
  neighbourSend,
  outputTargets,
  removeSend,
  routeOf,
  sendTargets,
  setKey,
  setOutput,
  setSend,
  targetText,
  togglePre,
} from "./routing";

const send = (to: number, level_db = 0, pre = false) => ({ to, level_db, pre });
/** Kick → Drums → Mix、Bass → マスター。Kick は Room と Hall へ、Room は Hall へ送る。 */
const kick = track({ id: 10, name: "Kick", output: 30, sends: [send(20, -6), send(21, -12.5, true)] });
const bass = track({ id: 11, name: "Bass" });
const room = bus("return", { id: 20, name: "Room", sends: [send(21, 3)] });
const hall = bus("return", { id: 21, name: "Hall" });
const drums = bus("group", { id: 30, name: "Drums", output: 31 });
const mix = bus("group", { id: 31, name: "Mix" });
const tracks = [kick, bass, room, hall, drums, mix];
const song = project({ tracks });

test("a return and a group are added as what they are, named by how many there are when sent", () => {
  expect(addReturn(song)).toEqual({ type: "return_add", name: "Return 3" });
  expect(addGroup(song)).toEqual({ type: "group_add", name: "Group 3" });
  expect(addGroup(project())).toEqual({ type: "group_add", name: "Group 1" });
});

test("outputs and sends name both ends by id", () => {
  expect(setOutput(10, 31)).toEqual({ type: "track_set_output", track: { id: 10 }, group: { id: 31 } });
  expect(setOutput(10, null)).toEqual({ type: "track_set_output", track: { id: 10 }, group: null });
  expect(setSend(10, 20, -3)).toEqual({ type: "send_set", track: { id: 10 }, to: { id: 20 }, level_db: -3 });
  expect(removeSend(10, 20)).toEqual({ type: "send_remove", track: { id: 10 }, to: { id: 20 } });
});

test("a send is added at the default level, unless it is there when sent", () => {
  const level_db = MIX_PARAMETERS.volume_db.default;
  expect(addSend(11, 20)(song)).toEqual({ type: "send_set", track: { id: 11 }, to: { id: 20 }, level_db });
  expect(addSend(10, 20)(song)).toBeNull();
  expect(addSend(99, 20)(song)).toBeNull();
});

test("a set of tracks has one name, whatever the order", () => {
  expect(keyOf([bass, kick])).toBe(keyOf([kick, bass]));
  expect(keyOf([bass, kick])).not.toBe(keyOf([bass, room]));
  expect(keyOf([])).toBe("");
});

test("what cannot be added now says why, in the words of the app", () => {
  const full = view({ refused_adds: [{ role: "return", reason: "at most 12" }] });
  expect([addRefusal(full, "return"), addRefusal(full, "group"), addRefusal(view(), "return")]).toEqual([
    "at most 12",
    null,
    null,
  ]);
});

test("pre and post turn over from what they are when sent", () => {
  expect(togglePre(10, 20)(song)).toEqual({ type: "send_set_pre", track: { id: 10 }, to: { id: 20 }, pre: true });
  expect(togglePre(10, 21)(song)).toMatchObject({ pre: false });
  expect(togglePre(11, 20)(song)).toBeNull();
  expect(togglePre(99, 20)(song)).toBeNull();
});

test("tracks are shown with the number the CLI takes", () => {
  expect(Array.from(labelsOf(tracks).values())).toEqual([
    "01 Kick",
    "02 Bass",
    "03 Room",
    "04 Hall",
    "05 Drums",
    "06 Mix",
  ]);
});

test("the targets are the groups and the returns; what cannot be chosen says why, in the app's words", () => {
  const refused_routes: RefusedRoutes[] = [
    { track: 31, outputs: [{ reason: "a loop", to: [30, 31] }], sends: [] },
    { track: 20, outputs: [{ reason: "never", to: [30, 31] }], sends: [{ reason: "itself", to: [20] }] },
  ];
  const shown = view({ project: song, refused_routes });
  expect(outputTargets(shown, bass)).toEqual([
    { id: 30, label: "05 Drums", refused: null },
    { id: 31, label: "06 Mix", refused: null },
  ]);
  expect(outputTargets(shown, mix).map((target) => targetText(target))).toEqual([
    "05 Drums — a loop",
    "06 Mix — a loop",
  ]);
  // 送っている先は、もう選択肢に出ない。
  expect(sendTargets(shown, room).map((target) => targetText(target))).toEqual(["03 Room — itself"]);
  expect(sendTargets(shown, bass).map((target) => targetText(target))).toEqual(["03 Room", "04 Hall"]);
  expect(sendTargets(shown, kick)).toEqual([]);
  // 断られるものが無いプロジェクトでは、項目ごと無い。
  expect(outputTargets(view({ project: song }), mix).every(({ refused }) => refused === null)).toBe(true);
});

test("a key is any other strip, by its ID; what cannot be a key says why", () => {
  const shown = view({ project: song, refused_keys: [{ device: 7, sources: [{ reason: "a loop", to: [30, 10] }] }] });
  expect(keyTargets(shown, kick, 7).map((target) => targetText(target))).toEqual([
    "02 Bass",
    "03 Room",
    "04 Hall",
    "05 Drums — a loop",
    "06 Mix",
  ]);
  expect(keyTargets(shown, bass, 8).every(({ refused }) => refused === null)).toBe(true);
  const command = { type: "device_set_key", track: { id: 11 }, device: { id: 7 } };
  expect(setKey(11, 7, 10)).toEqual({ ...command, source: { id: 10 } });
  expect(setKey(11, 7, null)).toEqual({ ...command, source: null });
});

test("the groups around a track are listed from the inside, and a loop does not hang the screen", () => {
  expect(groupsAround(tracks, kick)).toEqual([drums, mix]);
  expect(groupsAround(tracks, bass)).toEqual([]);
  const looped = { ...mix, output: 30 };
  expect(groupsAround([kick, drums, looped], kick)).toEqual([drums, looped]);
});

test("a route says how deep the track is, what it goes into, and the whole way to the master", () => {
  expect(routeOf(tracks, kick)).toEqual({
    depth: 2,
    output: "05 Drums",
    path: "05 Drums → 06 Mix → Master",
    sends: 2,
  });
  expect(routeOf(tracks, bass)).toEqual({ depth: 0, output: "Master", path: "Master", sends: 0 });
  // 行き先が 1 つしかないプロジェクトでは、何も出さない。
  expect(routeOf([kick, bass], bass)).toBeNull();
  expect(routeOf([bass, hall], bass)).not.toBeNull();
  expect(routeOf([bass, mix], bass)).not.toBeNull();
});

test("a group lists everything inside it, a return everything sent to it, and a track nothing", () => {
  expect(feedsOf(tracks, mix)).toEqual([
    { id: 30, text: "05 Drums", depth: 0 },
    { id: 10, text: "01 Kick", depth: 1 },
  ]);
  expect(feedsOf(tracks, hall).map(({ text }) => text)).toEqual(["01 Kick -12.5 dB pre", "03 Room 3 dB"]);
  expect(feedsOf(tracks, bass)).toEqual([]);
});

test("after a send is removed, the focus goes to the next one, or the one before it", () => {
  expect(neighbourSend(kick, 20)).toBe(21);
  expect(neighbourSend(kick, 21)).toBe(20);
  expect(neighbourSend(room, 21)).toBeNull();
  expect(neighbourSend(room, 20)).toBeNull();
});

test("a group counts everything inside it, nested groups and their members too", () => {
  const outer = bus("group", { id: 20 });
  const inner = bus("group", { id: 21, output: 20 });
  const empty = bus("group", { id: 22 });
  const lone = bus("return", { id: 23 });
  const inside = [track({ id: 1, output: 21 }), track({ id: 2, output: 20 }), track({ id: 3, output: 21 })];
  const all = [...inside, track({ id: 4 }), inner, outer, empty, lone];
  expect(
    all.map((one) =>
      flowOf(all, one)
        .inside.map(({ id }) => id)
        .toSorted((a, b) => a - b),
    ),
  ).toEqual([[], [], [], [], [1, 3], [1, 2, 3, 21], [], []]);
});
