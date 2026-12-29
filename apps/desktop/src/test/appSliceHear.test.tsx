// 切れ目から次までを聞く: 鳴らすのはアプリの試し聞きで、欄を離れたら止める。
import { act, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { TWICE_MS } from "../logic/preview";
import { loseOutput } from "./hearScene";
import { answeringTo, click, key, openSlices, partBecomes, partsHeard, pressAt, said } from "./sliceScene";

vi.mock(import("../api"));
afterEach(() => {
  vi.useRealTimers();
});

const hear = () => click("切れ目から次までを聞く");

test("a part is heard from the chosen line to the next, and a second press starts at the new line", async () => {
  await openSlices();
  await hear();
  await partBecomes({ state: "playing" });
  await key("ArrowRight", { metaKey: true });
  await key("ArrowRight", { metaKey: true });
  await key("Enter");
  await pressAt(420);
  await key("Enter");
  expect(partsHeard()).toEqual(["0-6000", "6000-30000", "42000-48000"]);
});

test.each([
  ["closing the row", () => click("スライス")],
  ["cutting", () => click("切り分ける")],
])("%s stops what plays, and only that", async (_, leave) => {
  await openSlices();
  await hear();
  await partBecomes({ state: "playing" });
  await leave();
  expect(partsHeard()).toEqual(["0-6000", "stop"]);
});

test("a cut that is refused has stopped the sound too", async () => {
  await openSlices();
  await hear();
  await partBecomes({ state: "playing" });
  answeringTo("cut", { kind: "rejected", message: "no" });
  await click("切り分ける");
  expect(said()).toBe("no");
  expect(partsHeard()).toEqual(["0-6000", "stop"]);
});

test("nothing is stopped when nothing plays", async () => {
  await openSlices();
  await hear();
  await partBecomes({ state: "ended" });
  await click("スライス");
  expect(partsHeard()).toEqual(["0-6000"]);
});

test("a part over 0 dB stops, and plays as it is only by a later press on the same line", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  await openSlices();
  await hear();
  await partBecomes({ state: "too_loud" });
  expect(said()).toBe("0 dB を超えるので止めました。もう 1 度押すと、このまま鳴らします");
  await hear();
  await partBecomes({ state: "too_loud" });
  vi.setSystemTime(Date.now() + TWICE_MS);
  await pressAt(60);
  await hear();
  await partBecomes({ state: "too_loud" });
  vi.setSystemTime(Date.now() + TWICE_MS);
  await hear();
  expect(partsHeard()).toEqual(["0-6000", "0-6000", "6000-30000", "over 6000-30000"]);
});

test("a missing file is said in the row, and without an output the button says why", async () => {
  await openSlices();
  answeringTo("hear", { kind: "sound_gone", message: "a.wav: No such file" });
  await hear();
  expect(said()).toContain("a.wav");
  await act(() => loseOutput());
  const button = screen.getByRole<HTMLButtonElement>("button", { name: "切れ目から次までを聞く" });
  expect([button.disabled, button.title]).toEqual([true, expect.stringContaining("音声の出力が動いていない")]);
});
