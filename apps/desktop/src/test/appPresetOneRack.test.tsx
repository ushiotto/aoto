// ラック 1 つのプリセット: 見出しから、そのラックを試す・保存する。「デバイスを足す」の一覧のいちばん下から、チェーンの末尾に足す。
import { act, fireEvent } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { PresetEntry } from "../types";
import { external, holdNextAnswer, seen } from "./appHarness";
import { CHAIN, panel as chainPanel, settled } from "./chainHarness";
import { present } from "./present";
import {
  chainPreset,
  click,
  enterName,
  loads,
  openLibrary,
  OTHER_PART,
  panel,
  preset,
  rowOf,
  shelfRequests,
} from "./presetScene";
import { chainOfRack, rackOf } from "./rackFixtures";
import { songWith } from "./rackScene";
import { press } from "./screenSteps";

vi.mock(import("../api"));

const [, drive, crush] = CHAIN.map(({ id }) => id);
const FIRST = rackOf(70, chainOfRack(71, [present(drive)]));
const SECOND = rackOf(80, chainOfRack(81, [present(crush)]), chainOfRack(82, []));
const SONG = songWith([FIRST, SECOND]);

/** ラック 2 の中のデバイスが、止まっている。 */
const TURNED = CHAIN.toSpliced(2, 1, { ...present(CHAIN[2]), bypassed: true });

const NOT_A_RACK = "it is not a rack";
const PUSH: PresetEntry = preset({
  name: "Push",
  kind: "rack",
  racks: 1,
  devices: ["drive", "filter"],
  misfits: [{ hosts: [], parts: ["notes", "instrument", "audio"], reason: "a rack goes in whole" }],
});
const instead = { hosts: [], parts: [], rack: true, reason: NOT_A_RACK };
const WARM = preset({ misfits: [...(preset().misfits ?? []), instead] });
const SYNTH = preset({
  name: "Synth",
  devices: ["instrument"],
  misfits: [{ hosts: [], parts: ["notes", "audio"], reason: OTHER_PART }],
});
const ENTRIES = [PUSH, WARM, SYNTH, chainPreset()];

const pre = (rack: number) => chainPanel().getByRole("button", { name: `Bass ラック ${rack} のプリセット` });
const adding = () => present(document.querySelector<HTMLSelectElement>(".chain-foot .chain-add"));

async function openBass(entries: readonly PresetEntry[] = ENTRIES, song = SONG) {
  await openLibrary(entries, song);
  await press("Bass のデバイスチェーン");
}
async function openRack(rack: number) {
  await openBass();
  fireEvent.click(pre(rack));
  await settled();
}
async function openEnd() {
  await openBass();
  fireEvent.change(adding(), { target: { value: "presets" } });
  await settled();
}

const headings = () => Array.from(document.querySelectorAll(".preset-heading"), (one) => one.textContent);

test("a rack is replaced by one preset after another, each on the rack the last one made", async () => {
  await openRack(2);
  expect(panel().getByText("Bass ラック 2")).toBeDefined();
  await click("Push を当てる");
  await click("Push を当てる");
  const [first, second] = loads();
  expect(first).toEqual({ op: "preset_load", name: "Push", track: { id: 10 }, replaces_rack: { id: 80 }, ...seen(0) });
  expect(second).toMatchObject({ op: "preset_load", name: "Push", ...seen(1) });
  expect(second).not.toMatchObject({ replaces_rack: { id: 80 } });
  expect(second).toHaveProperty("replaces_rack");
  expect(panel().getByText("Bass ラック 2")).toBeDefined();
  await click("プリセットの欄を閉じる");
  expect(document.activeElement).toBe(pre(2));
});

test("only racks take the place of a rack; the others say why", async () => {
  await openRack(1);
  expect(panel().getByRole("button", { name: "Push を当てる" })).toBeDefined();
  expect(headings()).toEqual(["ここでは使えない: デバイス 1 つのプリセット"]);
  expect(document.body.textContent).not.toContain(NOT_A_RACK);
});

test("the rack is saved by its own", async () => {
  await openRack(1);
  await click("保存…");
  await enterName("保存するプリセットの名前", "Mine");
  expect(shelfRequests()).toEqual([
    { op: "preset_save", name: "Mine", track: { id: 10 }, rack: { id: 70 }, ...seen(0) },
  ]);
});

const MIXED = songWith([FIRST, { ...SECOND, chains: SECOND.chains.map((own) => ({ ...own, gain_db: -3 })) }]);

test.each([
  ["the mix of a chain", MIXED],
  ["a device in it", songWith([FIRST, SECOND], TURNED)],
])("a rack that changed elsewhere after it was seen is not replaced: %s", async (_what, project) => {
  await openRack(2);
  external({ project, revision: 1 }, { op: "show" }, false);
  await click("Push を当てる");
  expect(loads()).toEqual([]);
  expect(panel().getByRole("alert").textContent).toContain("ほかで変わりました");
});

test.each([
  ["of the chain", () => chainPanel().getByRole("button", { name: "Bass のチェーンのプリセット" })],
  ["of another rack", () => pre(1)],
])("a late answer about a rack is not told in the panel %s", async (_where, opener) => {
  await openRack(2);
  const deliver = holdNextAnswer();
  await click("Push を当てる");
  await click("プリセットの欄を閉じる");
  fireEvent.click(opener());
  await act(async () => {
    deliver();
    await Promise.resolve();
  });
  await settled();
  expect(loads()).toHaveLength(1);
  expect(panel().queryByText(/当てました/u)).toBeNull();
});

test("a change in another rack does not stop it", async () => {
  await openRack(2);
  const other = songWith([{ ...FIRST, chains: FIRST.chains.map((own) => ({ ...own, muted: true })) }, SECOND]);
  external({ project: other, revision: 1 }, { op: "show" }, false);
  await click("Push を当てる");
  expect(loads()).toHaveLength(1);
});

test("the panel closes when its rack is gone", async () => {
  await openRack(2);
  await act(async () => {
    external({ project: songWith([FIRST]), revision: 1 }, { op: "dispatch", command: { type: "undo" } });
    await Promise.resolve();
  });
  expect(document.querySelector(".presets")).toBeNull();
});

test("at the end of the chain, racks and single devices are added, again and again; nothing is saved here", async () => {
  await openEnd();
  expect(panel().getByText("Bass の末尾に足す")).toBeDefined();
  expect(panel().queryByRole("button", { name: "保存…" })).toBeNull();
  await click("Push を当てる");
  await click("Warm を当てる");
  const end = { track: { id: 10 }, chain: "none" };
  expect(loads()).toEqual([
    { op: "preset_load", name: "Push", ...end, ...seen(0) },
    { op: "preset_load", name: "Warm", ...end, ...seen(1) },
  ]);
  await click("プリセットの欄を閉じる");
  // 足したもののうち、最後のものが開いている。
  expect(document.querySelectorAll(".chain-list > .device").length).toBeGreaterThan(2);
  expect(present(document.querySelector(".chain-list > li:last-child")).classList).toContain("open");
  expect(document.activeElement).toBe(adding());
});

test("instruments and whole chains do not go to the end, and say so", async () => {
  await openEnd();
  expect(headings()).toEqual(["ここでは使えない: 音源のプリセット", "ここでは使えない: チェーン全体のプリセット"]);
  expect(rowOf("Synth").querySelector(".preset-load")).toHaveProperty("disabled", true);
});
