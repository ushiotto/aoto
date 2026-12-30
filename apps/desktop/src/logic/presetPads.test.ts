import { expect, test } from "vitest";
import { drumTrack, padOn } from "../test/padFixture";
import { track } from "../test/fixtures";
import { present } from "../test/present";
import { samplerDevice } from "../test/samplerFixture";
import { padsKept } from "./presetPads";
import type { PresetAim } from "./presetTrail";

const PADS = [padOn(1, 36, null), padOn(2, 38, null)];
const WHOLE: PresetAim = { host: 10, device: null };

test("a kit says how many pads it keeps, and that their names go with it", () => {
  const kit = drumTrack(PADS);
  const text = padsKept(kit, WHOLE);
  expect(text).toContain("2 枚");
  expect(text).toContain("ファイルの名前");
  expect(padsKept(kit, { ...WHOLE, device: samplerDevice(null).id })).toBe(text);
});

test("where no pads go in, nothing is said", () => {
  const effect = { ...present(track().devices.find(({ kind }) => kind === "filter")), id: 77 };
  const plain = drumTrack(PADS);
  const kit = { ...plain, devices: [...plain.devices, effect] };
  expect(padsKept(kit, { ...WHOLE, device: effect.id })).toBeNull();
  expect(padsKept(kit, { ...WHOLE, rack: 5 })).toBeNull();
  expect(padsKept(kit, { ...WHOLE, into: "end" })).toBeNull();
  expect(padsKept(drumTrack([]), WHOLE)).toBeNull();
  // ほかの音源を選んでいるあいだの、隠れているパッドは入らない。
  expect(padsKept(drumTrack(PADS, "saw"), WHOLE)).toBeNull();
});
