import { expect, test } from "vitest";
import { eqDevice } from "../test/deviceFixtures";
import { project, track, view } from "../test/fixtures";
import { present } from "../test/present";
import type { DocumentRequest } from "./request";
import {
  chainChanged,
  deleteRequest,
  deviceNow,
  folderRequest,
  loadRequest,
  passageOf,
  passedOn,
  renameRequest,
  saveRequest,
  shelvedBy,
  type Heirs,
} from "./presets";

const NONE: Heirs = new Map();
const chain = (...ids: number[]) => track({ devices: ids.map((id) => eqDevice({ id })) });
const song = (...ids: number[]) => view({ project: project({ tracks: [chain(...ids)] }), revision: 3 });
const SEEN = { expected_document: view().document, expected_revision: 3 };
const WHOLE = { host: 10, device: null };
const SECOND = { host: 10, device: 2 };

test("a request points at the chain, or at the device to replace or to save, and says what it saw", () => {
  const now = song(1, 2, 3);
  expect(loadRequest("Bass", WHOLE, now, NONE)).toEqual({
    op: "preset_load",
    name: "Bass",
    track: { id: 10 },
    ...SEEN,
  });
  expect(loadRequest("Warm", SECOND, now, NONE)).toMatchObject({ replaces: { id: 2 } });
  expect(saveRequest("Warm", false, SECOND, now, NONE)).toEqual({
    op: "preset_save",
    name: "Warm",
    track: { id: 10 },
    device: { id: 2 },
    ...SEEN,
  });
  expect(saveRequest("Bass", true, { host: "master", device: null }, now, NONE)).toEqual({
    op: "preset_save",
    name: "Bass",
    track: "master",
    overwrite: true,
    ...SEEN,
  });
  expect(renameRequest("A", "B", now)).toEqual({ op: "preset_rename", from: "A", to: "B", ...SEEN });
  expect(deleteRequest("A", now)).toEqual({ op: "preset_delete", name: "A", ...SEEN });
  expect(folderRequest(null, now)).toEqual({ op: "library_set", folder: null, ...SEEN });
});

test("without the chain or the device nothing is sent", () => {
  for (const aim of [
    { host: 99, device: null },
    { host: 10, device: 9 },
  ]) {
    expect(loadRequest("Bass", aim, song(1, 2, 3), NONE)).toContain("もうありません");
    expect(saveRequest("Bass", false, aim, song(1, 2, 3), NONE)).toContain("もうありません");
  }
});

test("the device that took the place of the one that was replaced is followed, back and forth", () => {
  const once = passedOn(NONE, SECOND, { now: song(1, 2, 3), view: song(1, 7, 3) });
  const twice = passedOn(once, SECOND, { now: song(1, 7, 3), view: song(1, 8, 3) });
  expect([2, 7, 8, 9].map((id) => deviceNow(chain(1, id, 3), 2, twice))).toEqual([2, 7, 8, null]);
  expect(loadRequest("Warm", SECOND, song(1, 8, 3), twice)).toMatchObject({ replaces: { id: 8 } });
  // 取り消して、別のものを当てた。
  const other = passedOn(twice, SECOND, { now: song(1, 2, 3), view: song(1, 9, 3) });
  expect(deviceNow(chain(1, 9, 3), 2, other)).toBe(9);
});

test("nothing is followed when the chain changed elsewhere, stayed, or was loaded as a whole", () => {
  const now = song(1, 2, 3);
  expect(passedOn(NONE, SECOND, { now, view: song(1, 7, 4) })).toBe(NONE);
  expect(passedOn(NONE, SECOND, { now, view: song(1, 7) })).toBe(NONE);
  expect(passedOn(NONE, SECOND, { now, view: now })).toBe(NONE);
  expect(passedOn(NONE, WHOLE, { now, view: song(1, 7, 3) })).toBe(NONE);
  expect(passedOn(NONE, { host: 99, device: 2 }, { now, view: song(1, 7, 3) })).toBe(NONE);
  // 輪になっても、止まる。
  expect(
    deviceNow(
      chain(1),
      5,
      new Map([
        [5, 6],
        [6, 5],
      ]),
    ),
  ).toBeNull();
});

test("a request from outside that may have changed the library is counted", () => {
  const changes: DocumentRequest[] = [
    { op: "preset_save", name: "A", track: 1 },
    { op: "preset_rename", from: "A", to: "B" },
    { op: "preset_delete", name: "A" },
    { op: "library_set", folder: null },
  ];
  const state = { shelved: 4 };
  expect(changes.map((request) => shelvedBy(state, request).shelved)).toEqual([5, 5, 5, 5]);
  expect(shelvedBy(state, { op: "preset_load", name: "A", track: 1 })).toBe(state);
  expect(shelvedBy(state, { op: "preset_list" })).toBe(state);
});

test("the chain that was seen has to be there, except for what the user loaded meanwhile", () => {
  const [one, two, other] = [song(1, 2, 3), song(1, 7, 3), song(1, 2, 3, 4)];
  const mine = [passageOf(SECOND, { now: one, view: two })];
  const heirs = passedOn(NONE, SECOND, { now: one, view: two });
  for (const aim of [WHOLE, SECOND]) {
    expect(chainChanged(aim, { seen: one, now: one }, [], NONE)).toBeNull();
    expect(chainChanged(aim, { seen: one, now: other }, [], NONE)).toContain("ほかで変わりました");
    expect(chainChanged(aim, { seen: one, now: two }, mine, heirs)).toBeNull();
    expect(chainChanged(aim, { seen: one, now: two }, [], heirs)).not.toBeNull();
    // 自分が当てる前に、ほかが変えていた。
    expect(chainChanged(aim, { seen: other, now: two }, mine, heirs)).not.toBeNull();
    // 当てたのは、別のチェーン。
    expect(chainChanged(aim, { seen: one, now: two }, [{ ...present(mine[0]), host: "master" }], heirs)).not.toBeNull();
  }
});

const turned = (id: number) =>
  view({
    project: project({
      tracks: [track({ devices: [1, 2, 3].map((own) => eqDevice({ id: own, bypassed: own === id })) })],
    }),
  });

const between = (id: number) => ({ seen: song(1, 2, 3), now: turned(id) });

test("a setting counts when it would be replaced: of the device, or of any device of the chain", () => {
  expect(chainChanged(SECOND, between(3), [], NONE)).toBeNull();
  expect(chainChanged(SECOND, between(2), [], NONE)).not.toBeNull();
  expect(chainChanged(WHOLE, between(3), [], NONE)).not.toBeNull();
});
