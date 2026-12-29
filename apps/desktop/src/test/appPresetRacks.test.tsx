// ラックのあるチェーンごとのプリセット: 保存と置き換え、ほかで変わったラック。
import { expect, test, vi } from "vitest";
import { external, seen } from "./appHarness";
import { CHAIN } from "./chainHarness";
import {
  chainPreset,
  click,
  enterName,
  loads,
  openChainPresets,
  openLibrary,
  panel,
  shelfRequests,
} from "./presetScene";
import { present } from "./present";
import { chainOfRack, rackOf } from "./rackFixtures";
import { songWith } from "./rackScene";

vi.mock(import("../api"));

const CLEAN = chainOfRack(71, [present(CHAIN[1]).id], { name: "Clean" });
const EMPTY = chainOfRack(72, []);
const SONG = songWith([rackOf(70, CLEAN, EMPTY)]);
const BASS = { track: { id: 10 }, ...seen(0) };

test("a whole chain with a rack is replaced like any other, and the list says how many racks a preset has", async () => {
  await openLibrary([chainPreset({ racks: 2 })], SONG);
  await openChainPresets();
  expect(panel().getByText("チェーン · ラック 2 · Source, Drive")).toBeDefined();
  await click("Bass を当てる");
  expect(loads()).toEqual([{ op: "preset_load", name: "Bass", ...BASS }]);
});

test("a whole chain with a rack is saved like any other", async () => {
  await openLibrary([], SONG);
  await openChainPresets();
  await click("保存…");
  await enterName("保存するプリセットの名前", "Mine");
  expect(shelfRequests()).toEqual([{ op: "preset_save", name: "Mine", ...BASS }]);
});

test("a rack that someone else mixed after it was seen is not replaced with its chain", async () => {
  await openLibrary([chainPreset({ racks: 1 })], SONG);
  await openChainPresets();
  // 画面には、まだ届いていない。
  const mixed = songWith([rackOf(70, CLEAN, { ...EMPTY, muted: true })]);
  external({ project: mixed, revision: 1 }, { op: "show" }, false);
  await click("Bass を当てる");
  expect(loads()).toEqual([]);
  expect(panel().getByRole("alert").textContent).toContain("ほかで変わりました");
});
