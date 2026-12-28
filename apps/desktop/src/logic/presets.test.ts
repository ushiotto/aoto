import { expect, test } from "vitest";
import { eqDevice } from "../test/deviceFixtures";
import { project, track, view } from "../test/fixtures";
import { chainOfRack, rackOf } from "../test/rackFixtures";
import { present } from "../test/present";
import type { DocumentRequest } from "./request";
import { deleteRequest, folderRequest, loadRequest, renameRequest, saveRequest, shelvedBy } from "./presets";
import type { Heirs } from "./presetTrail";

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
  expect(saveRequest({ name: "Warm" }, SECOND, now, NONE)).toEqual({
    op: "preset_save",
    name: "Warm",
    track: { id: 10 },
    device: { id: 2 },
    ...SEEN,
  });
  expect(saveRequest({ name: "Bass", seen: "b1" }, { host: "master", device: null }, now, NONE)).toEqual({
    op: "preset_save",
    name: "Bass",
    track: "master",
    overwrite: "b1",
    ...SEEN,
  });
  expect(renameRequest({ name: "A", seen: "a1" }, "B", now)).toEqual({
    op: "preset_rename",
    from: "A",
    seen: "a1",
    to: "B",
    ...SEEN,
  });
  expect(deleteRequest({ name: "A", seen: "a1" }, now)).toEqual({
    op: "preset_delete",
    name: "A",
    seen: "a1",
    ...SEEN,
  });
  expect(folderRequest(null, now)).toEqual({ op: "library_set", folder: null, ...SEEN });
});

test("without the chain or the device nothing is sent", () => {
  for (const aim of [
    { host: 99, device: null },
    { host: 10, device: 9 },
  ]) {
    expect(loadRequest("Bass", aim, song(1, 2, 3), NONE)).toContain("もうありません");
    expect(saveRequest({ name: "Bass" }, aim, song(1, 2, 3), NONE)).toContain("もうありません");
  }
});

test("a request from outside that may have changed the library is counted", () => {
  const changes: DocumentRequest[] = [
    { op: "preset_save", name: "A", track: 1 },
    { op: "preset_rename", from: "A", seen: "a1", to: "B" },
    { op: "preset_delete", name: "A", seen: "a1" },
    { op: "library_set", folder: null },
  ];
  const state = { shelved: 4 };
  expect(changes.map((request) => shelvedBy(state, request).shelved)).toEqual([5, 5, 5, 5]);
  expect(shelvedBy(state, { op: "preset_load", name: "A", track: 1 })).toBe(state);
  expect(shelvedBy(state, { op: "preset_list" })).toBe(state);
});

test("a chain of a rack is named by its rack and chain, and has to be there still", () => {
  const effect = present(track().devices[1]);
  const racked = (...lanes: number[]) =>
    view({
      project: project({
        tracks: [
          track({ racks: [rackOf(70, chainOfRack(71, [effect.id]), ...lanes.map((id) => chainOfRack(id, [])))] }),
        ],
      }),
      revision: 3,
    });
  const aim = { host: 10, device: null, into: { rack: 70, chain: 72 } };
  expect(loadRequest("Warm", aim, racked(72), NONE)).toEqual({
    op: "preset_load",
    name: "Warm",
    track: { id: 10 },
    chain: { rack: { id: 70 }, chain: { id: 72 } },
    ...SEEN,
  });
  expect(loadRequest("Warm", aim, racked(), NONE)).toContain("チェーンが、もうありません");
  expect(loadRequest("Warm", { ...aim, host: 99 }, racked(72), NONE)).toContain("もうありません");
});
