// デバイスチェーンの欄のラック: 並び、開く・たたむ、中のデバイスの操作、消したあとのフォーカス、外からの変更。
import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { Rack } from "../types";
import { answering, external, renderApp, requests, sent, serve } from "./appHarness";
import { CHAIN, chainApp, down, move, order, panel, press, settled, up } from "./chainHarness";
import { compressorDevice } from "./deviceFixtures";
import { project, track, view } from "./fixtures";
import { present } from "./present";
import { ENTRIES, openChainPresets, openLibrary } from "./presetScene";
import { chainOfRack, rackOf } from "./rackFixtures";

vi.mock(import("../api"));

const [, drive, crush, filter, gain, eq, saturator] = CHAIN;
if (!drive || !crush || !filter || !gain || !eq || !saturator) throw new Error("the chain has 7 devices");
/** 音源、[歪み, クラッシャー | フィルター | 空]、音量、EQ、サチュレーター。 */
const RACK = rackOf(
  70,
  chainOfRack(71, [drive.id, crush.id], { name: "Clean" }),
  chainOfRack(72, [filter.id], { name: "Dirt", muted: true, gain_db: -6 }),
  chainOfRack(73, []),
);
const songWith = (racks: Rack[], devices = CHAIN) =>
  project({ tracks: [track({ devices: [...devices], racks }), track({ id: 11, name: "Drums" })] });

async function openRacks(racks: Rack[] = [RACK], devices = CHAIN) {
  serve(view({ project: songWith(racks, devices) }));
  answering(chainApp);
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass のデバイスチェーン" }));
  return user;
}
/** 見えているデバイス。 */
const shown = () => order().filter((name) => name !== "?");
const rows = () => panel().getAllByRole("button", { name: /^Bass ラック/u });
const row = (at: number) => rows()[at - 1] ?? document.body;
const grip = (name: string) => panel().getByRole("button", { name: `Bass ${name} を並べ替える` });
/** 一覧に並ぶものを、20 px ずつの高さに置く。 */
function stack(list: Element | null) {
  for (const [at, item] of Array.from(present(list).children).entries())
    vi.spyOn(item, "getBoundingClientRect").mockReturnValue(new DOMRect(0, at * 20, 100, 20));
}
const presetFace = () => screen.getByRole("region", { name: "プリセット" });
const saveButton = () => screen.getByRole("button", { name: "保存…" });
const open = () => rows().map((one) => one.getAttribute("aria-expanded"));

test("a rack shows every chain, and the devices of one", async () => {
  await openRacks();
  expect(rows().map((one) => one.textContent)).toEqual(["▾ 1Clean0 dB2", "▸ 2DirtMute-6 dB1", "▸ 3(名前なし)0 dB空"]);
  // order() は入れ子の行も数えるので、名前の重なりを除く。
  expect([...new Set(shown())]).toEqual(["1 Source", "2 Drive", "3 Crush", "5 Gain", "6 EQ", "7 Saturator"]);
  expect(screen.getByRole("button", { name: "Bass のデバイスチェーン" }).title).toContain("ラック 1");
});

test("a row opens its chain and folds the other, folds itself, and sends nothing", async () => {
  const user = await openRacks();
  await user.click(row(2));
  expect(open()).toEqual(["false", "true", "false"]);
  expect(panel().getByRole("button", { name: "Bass 4 Filter" })).toBeDefined();
  expect(panel().queryByRole("button", { name: "Bass 2 Drive" })).toBeNull();
  await user.click(row(3));
  expect(panel().getByText(/入った音がそのまま出ている/u)).toBeDefined();
  await user.keyboard("{Enter}");
  expect(open()).toEqual(["false", "false", "false"]);
  expect(document.activeElement).toBe(row(3));
  expect(requests()).toEqual([]);
});

test("a dragged device stays in its chain, and one outside goes over the rack as a whole", async () => {
  await openRacks();
  stack(grip("2 Drive").closest("ol"));
  down(grip("2 Drive"), 0, 5);
  move(grip("2 Drive"), 0, 500);
  expect(document.querySelector(".rack-devices.drop-last")).not.toBeNull();
  expect(document.querySelector(".chain-list.drop-last")).toBeNull();
  up(grip("2 Drive"), 0, 500);
  expect(sent()).toMatchObject({ type: "device_move", device: { id: drive.id }, position: 3 });
  await settled();
  stack(document.querySelector(".chain-list"));
  down(grip("6 EQ"), 0, 70);
  move(grip("6 EQ"), 0, 25);
  expect(document.querySelectorAll(".drop-before")).toHaveLength(1);
  expect(document.querySelector(".rack.drop-before")).not.toBeNull();
  up(grip("6 EQ"), 0, 25);
  expect(sent()).toMatchObject({ type: "device_move", device: { id: eq.id }, position: 2 });
});

test("a drag ends when the racks change, even if the order of the devices does not", async () => {
  await openRacks();
  stack(document.querySelector(".chain-list"));
  const held = grip("6 EQ");
  down(held, 0, 70);
  move(held, 0, 5);
  expect(document.querySelector(".drop-before")).not.toBeNull();
  act(() => {
    external({ project: songWith([]), revision: 9 }, { op: "show" });
  });
  up(held, 0, 5);
  expect(requests().filter(({ op }) => op === "dispatch")).toEqual([]);
});

test("command and an arrow go over the rack, and stop at the end of a chain", async () => {
  const user = await openRacks();
  panel().getByRole("button", { name: "Bass 5 Gain" }).focus();
  await user.keyboard("{Meta>}{ArrowUp}{/Meta}");
  expect(sent()).toMatchObject({ device: { id: gain.id }, position: 2 });
  await settled();
  const before = requests().length;
  const crushed = panel().getByRole("button", { name: /^Bass \d Crush$/u });
  crushed.focus();
  await user.keyboard("{Meta>}{ArrowDown}{/Meta}");
  expect(requests()).toHaveLength(before);
});

test("removing the last device of a rack says that the rack goes too", async () => {
  await openRacks([rackOf(70, chainOfRack(71, [drive.id]), chainOfRack(72, []))]);
  press("Bass 2 Drive を消す");
  expect(panel().getByText("Remove 2 Drive + rack?")).toBeDefined();
  press("No");
  press("Bass 3 Crush を消す");
  expect(panel().getByText("Remove 3 Crush?")).toBeDefined();
});

test("after a removal the focus is on the neighbour in the chain, or on the row of the emptied chain", async () => {
  const user = await openRacks();
  press("Bass 2 Drive を消す");
  await user.click(panel().getByRole("button", { name: "Yes" }));
  expect(sent()).toMatchObject({ type: "device_remove", device: { id: drive.id } });
  expect(document.activeElement?.textContent).toMatch(/Crush$/u);
  await user.click(row(2));
  fireEvent.click(panel().getByRole("button", { name: /^Bass \d Filter を消す$/u }));
  await user.click(panel().getByRole("button", { name: "Yes" }));
  expect(document.activeElement).toBe(row(2));
});

test("a rack that comes back by undo opens by the first rule, and takes no focus", async () => {
  const user = await openRacks();
  await user.click(row(2));
  const elsewhere = panel().getByRole("button", { name: "Bass 5 Gain" });
  elsewhere.focus();
  act(() => {
    external({ project: songWith([]), revision: 9 }, { op: "show" });
  });
  expect(panel().queryAllByRole("button", { name: /^Bass ラック/u })).toEqual([]);
  act(() => {
    external({ project: songWith([RACK]), revision: 10 }, { op: "show" });
  });
  expect(open()).toEqual(["true", "false", "false"]);
  expect(document.activeElement).toBe(elsewhere);
});

test("a compressor in a rack says why it has no key, one outside has the field", async () => {
  const inside = compressorDevice({ id: 2001 });
  const outside = compressorDevice({ id: 2002 });
  await openRacks([rackOf(70, chainOfRack(71, [inside.id]))], [...track().devices, inside, outside]);
  press("Bass 6 Compressor");
  expect(panel().getByText(/ラックの中では/u)).toBeDefined();
  expect(panel().queryByRole("combobox", { name: "Bass 6 Compressor の鍵" })).toBeNull();
  press("Bass 7 Compressor");
  expect(panel().getByRole("combobox", { name: "Bass 7 Compressor の鍵" })).toBeDefined();
});

test("the presets of a whole chain with a rack say why not; those of one device in it work", async () => {
  await openLibrary(ENTRIES, songWith([RACK]));
  await openChainPresets();
  expect(document.querySelectorAll("[data-preset]")).toHaveLength(ENTRIES.length);
  expect(presetFace().textContent).toContain("ラックのあるチェーンは");
  expect(saveButton()).toHaveProperty("disabled", true);
  fireEvent.click(screen.getByRole("button", { name: "プリセットの欄を閉じる" }));
  press("Bass 2 Drive");
  press("Bass 2 Drive のプリセット");
  await settled();
  expect(presetFace().textContent).not.toContain("ラックのあるチェーンは");
  expect(saveButton()).toHaveProperty("disabled", false);
});

test("a chosen chain that goes while its rack stays is forgotten", async () => {
  const user = await openRacks();
  await user.click(row(3));
  expect(open()).toEqual(["false", "false", "true"]);
  act(() => {
    external({ project: songWith([{ ...RACK, chains: RACK.chains.slice(0, 2) }]), revision: 9 }, { op: "show" });
  });
  expect(open()).toEqual(["true", "false"]);
  act(() => {
    external({ project: songWith([RACK]), revision: 10 }, { op: "show" });
  });
  expect(open()).toEqual(["true", "false", "false"]);
});

test("a device dropped past the middle of a rack goes behind it, however low its first device is", async () => {
  await openRacks();
  stack(document.querySelector(".chain-list"));
  vi.spyOn(present(grip("2 Drive").closest("li")), "getBoundingClientRect").mockReturnValue(new DOMRect(0, 36, 100, 4));
  down(grip("6 EQ"), 0, 70);
  // ラックは 20 から 40。中のデバイスは 36 から 40。
  move(grip("6 EQ"), 0, 32);
  up(grip("6 EQ"), 0, 32);
  expect(sent()).toMatchObject({ type: "device_move", device: { id: eq.id }, position: 5 });
});
