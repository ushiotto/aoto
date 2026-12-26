// プリセットを当てるあいだに、ほかが先に変えたもの: チェーン、当てたデバイス、一覧の並び。
import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { answering, endJob, external } from "./appHarness";
import { CHAIN, settled } from "./chainHarness";
import { eqDevice } from "./deviceFixtures";
import { project, track } from "./fixtures";
import { present } from "./present";
import {
  chainPreset,
  libraryBecomes,
  preset,
  click,
  jobOf,
  loads,
  openChainPresets,
  openFilterPresets,
  openLibrary,
  panel,
  slowly,
  SONG,
} from "./presetScene";
import type { Device } from "../types";

vi.mock(import("../api"));

/** Bass のチェーンが `devices` の曲。 */
const songWith = (devices: readonly Device[]) =>
  project({ tracks: [track({ devices: [...devices] }), ...SONG.tracks.slice(1)] });

test("the panel stays while the new device is on screen before the answer says where it came from", async () => {
  await openLibrary();
  await openFilterPresets();
  const job = jobOf("preset");
  answering(slowly("Warm", job));
  await click("Warm を当てる");
  const changed = songWith([...CHAIN.slice(0, 3), eqDevice({ id: 77 }), ...CHAIN.slice(4)]);
  external({ project: changed, revision: 1 }, { op: "show" });
  await settled();
  expect(panel().getByText("Bass のデバイス")).toBeDefined();
  const [sent] = loads();
  endJob(job.id, present(sent), { project: changed, revision: 1 });
  await settled();
  expect(panel().getByText("Bass 4 EQ")).toBeDefined();
});

test("a chain that someone else changed after it was seen is not replaced, and it says so", async () => {
  await openLibrary();
  await openChainPresets();
  // 画面には、まだ届いていない。
  external({ project: songWith([...CHAIN, eqDevice({ id: 77 })]), revision: 1 }, { op: "show" }, false);
  await click("Bass を当てる");
  expect(loads()).toEqual([]);
  expect(panel().getByRole("alert").textContent).toContain("ほかで変わりました");
});

test("a change by someone else between two loads stops the second one", async () => {
  await openLibrary();
  await openChainPresets();
  const job = jobOf("preset");
  answering(slowly("Bass", job));
  await click("Bass を当てる");
  await click("aoto の Acid を当てる");
  const [first] = loads();
  endJob(job.id, present(first), { project: songWith([...CHAIN]), revision: 1 });
  external({ project: songWith([...CHAIN, eqDevice({ id: 77 })]), revision: 2 }, { op: "show" }, false);
  await settled();
  expect(loads()).toHaveLength(1);
  expect(panel().getByRole("alert").textContent).toContain("ほかで変わりました");
});

test("a list that is read again under the hand loads the preset by its name, not by its row", async () => {
  await openLibrary();
  await openChainPresets();
  const row = screen.getByRole("button", { name: "Warm を当てる" });
  act(() => {
    row.focus();
  });
  libraryBecomes([chainPreset({ name: "Aaa" }), chainPreset({ name: "Abc" }), preset()]);
  act(() => {
    external({}, { op: "preset_save", name: "Aaa", track: 1 });
  });
  await settled();
  expect(document.activeElement).toBe(row);
  fireEvent.click(row, { detail: 0 });
  await settled();
  expect(loads()).toMatchObject([{ name: "Warm" }]);
});
