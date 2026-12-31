import { expect, test } from "vitest";
import { NAMES } from "../../test/refusals";
import { missingText } from "./missing";

test("by number, it says which number is not there, and in what", () => {
  expect(missingText({ name: "no_such_scene", of: 9 }, NAMES)).toBe("シーン 9 はありません");
  expect(missingText({ name: "no_such_rack", of: { track: "master", rack: 1 } }, NAMES)).toBe(
    "マスターに、ラック 1 はありません",
  );
  expect(missingText({ name: "no_such_placement", of: { track: { id: 1 }, placement: 4 } }, NAMES)).toBe(
    "「Bass」の曲に、配置 4 はありません",
  );
  const macro = { rack: 1, macro: 3 };
  expect(missingText({ name: "no_such_macro", of: { track: 1, macro } }, NAMES)).toBe(
    "「Bass」に、マクロ 3 はありません",
  );
});

test("by ID, it was there, and is gone", () => {
  const track = { id: 1 };
  expect(missingText({ name: "no_such_device", of: { track, device: { id: 104 } } }, NAMES)).toBe(
    "「Bass 4 Filter」は、もうありません",
  );
  expect(missingText({ name: "no_such_clip", of: { track, clip: { clip: 5 } } }, NAMES)).toBe(
    "そのクリップは、もうありません",
  );
  expect(missingText({ name: "no_such_lfo", of: { track, lfo: { id: 5 } } }, NAMES)).toBe(
    "その LFO は、もうありません",
  );
});
