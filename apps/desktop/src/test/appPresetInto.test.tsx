// プリセットを、ラックのチェーンに直接足す: 「＋」の一覧のいちばん下から欄を開き、足したものは、閉じたあとの並びで開いている。
import { act, fireEvent } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { external, holdNextAnswer, seen } from "./appHarness";
import { CHAIN, panel as chainPanel, settled } from "./chainHarness";
import { project, track } from "./fixtures";
import { present } from "./present";
import { click, loads, names, openLibrary, panel, rowOf } from "./presetScene";
import { chainOfRack, rackOf } from "./rackFixtures";
import { opened } from "./rackScene";
import { press } from "./screenSteps";

vi.mock(import("../api"));

const [, drive, crush] = CHAIN;
if (!drive || !crush) throw new Error("the chain has 7 devices");
const RACK = rackOf(70, chainOfRack(71, [drive.id]), chainOfRack(72, [crush.id]), chainOfRack(73, []));
const songWith = (...racks: (typeof RACK)[]) => project({ tracks: [track({ devices: [...CHAIN], racks })] });
const LANE = "Bass ラック 1 チェーン 3 (名前なし)";
const plus = () => chainPanel().getByRole("combobox", { name: `${LANE} にエフェクトを足す` });

/** 空のチェーン 3 を開いて、「＋」から「プリセット…」を選ぶ。 */
async function openInto() {
  await openLibrary(undefined, songWith(RACK));
  await press("Bass のデバイスチェーン");
  await press(LANE);
  fireEvent.change(plus(), { target: { value: "presets" } });
  await settled();
}

test("a preset goes to the end of the chain, and the next click adds another one behind it", async () => {
  await openInto();
  expect(panel().getByText(`${LANE} に足す`)).toBeDefined();
  await click("Warm を当てる");
  await click("aoto の Dark を当てる");
  const into = { track: { id: 10 }, chain: { rack: { id: 70 }, chain: { id: 73 } } };
  expect(loads()).toEqual([
    { op: "preset_load", name: "Warm", ...into, ...seen(0) },
    { op: "preset_load", name: "factory:Dark", ...into, ...seen(1) },
  ]);
  expect(panel().getByRole("status").textContent).toContain("「Dark」を当てました");
  await click("プリセットの欄を閉じる");
  expect(opened()).toEqual(["false", "false", "true"]);
  expect(document.querySelectorAll(".rack-devices .device")).toHaveLength(2);
  // 足したもののうち、最後のものが開いている。
  expect(document.querySelector(".rack-devices .device.open .device-name")).toBe(
    Array.from(document.querySelectorAll(".rack-devices .device-name")).at(-1),
  );
  expect(document.activeElement).toBe(plus());
});

test("closed without a choice, the empty chain is open again, with the focus where it was", async () => {
  await openInto();
  await click("プリセットの欄を閉じる");
  expect(loads()).toEqual([]);
  expect(opened()).toEqual(["false", "false", "true"]);
  expect(document.activeElement).toBe(plus());
});

test("whole chains do not go into a chain and say so; there is nothing to save here", async () => {
  await openInto();
  expect(names().slice(0, 2)).toEqual(["factory:Dark", "Warm"]);
  expect(rowOf("Bass").querySelector(".preset-load")?.getAttribute("aria-label")).toBe(
    "Bass はここでは使えません: チェーン全体のプリセット",
  );
  expect(panel().queryByRole("button", { name: "保存…" })).toBeNull();
});

test("the panel closes when its chain is gone, and what was waiting is not sent", async () => {
  await openInto();
  const deliver = holdNextAnswer();
  await click("Warm を当てる");
  await click("aoto の Dark を当てる");
  await act(async () => {
    external(
      { project: songWith(rackOf(70, chainOfRack(71, [drive.id]), chainOfRack(72, [crush.id]))), revision: 9 },
      { op: "dispatch", command: { type: "undo" } },
    );
    await Promise.resolve();
  });
  expect(document.querySelector(".presets")).toBeNull();
  await act(async () => {
    deliver();
    await Promise.resolve();
  });
  await settled();
  expect(loads()).toHaveLength(1);
  expect(present(document.querySelector(".chain-list"))).toBeDefined();
});
