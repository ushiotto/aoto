// 音源の前のデバイスの画面: スケールとコードの音がいつも読める、足すと音源の前に入る。
import { expect, test, vi } from "vitest";
import { sent } from "./appHarness";
import { openChain, order, panel, press, settled, spoken } from "./chainHarness";
import { chordDevice, scaleDevice } from "./deviceFixtures";
import { track } from "./fixtures";

vi.mock(import("../api"));

const NOTED = [
  scaleDevice({ scale_root: "a", scale_type: "minor" }),
  chordDevice({ chord1: 3, chord2: 7 }),
  ...track().devices,
];

test("the notes of a scale and a chord are readable without opening the device", async () => {
  await openChain(NOTED);
  const scale = panel().getByRole("figure", { name: "Bass 1 Scale の音" });
  expect(scale.textContent).toContain("A minor: A B C D E F G");
  expect(Array.from(scale.querySelectorAll(".scale-key.in"), (key) => key.textContent)).toEqual([
    "C",
    "D",
    "E",
    "F",
    "G",
    "B",
  ]);
  expect(panel().getByText("弾いた音 +3 +7 = minor")).toBeTruthy();
});

test("a note device is added before the source and opens", async () => {
  const user = await openChain(NOTED);
  await user.selectOptions(panel().getByRole("combobox", { name: "デバイスを足す" }), "chord");
  expect(sent()).toMatchObject({ type: "device_insert", position: 3, kind: "chord" });
  await settled();
  expect(order().slice(0, 4)).toEqual(["1 Scale", "2 Chord", "3 Chord", "4 Source"]);
  expect(spoken("Bass 3 Chord Note 1")).toBe("0 st");
});

test("the values of a chord are the same dials as every other device's", async () => {
  await openChain(NOTED);
  press("Bass 2 Chord");
  expect(spoken("Bass 2 Chord Note 2")).toBe("7 st");
  expect(spoken("Bass 2 Chord Note 2 velocity")).toBe("1");
});
