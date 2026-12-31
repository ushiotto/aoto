import { expect, test } from "vitest";
import { SOMETHING } from "../../test/refusals";
import { finderIn, quoted } from "./find";

const found = finderIn(SOMETHING);

test("things are found by ID anywhere in the project, under the names the screen reads out", () => {
  expect(found.trackNamed({ id: 2 }).known).toBe("「Room」");
  expect(found.trackNamed(1).known).toBe("「Bass」");
  expect(found.deviceNamed(104).known).toBe("「Bass 4 Filter」");
  expect(found.rackNamed(7).known).toBe("「Bass ラック 1」");
  expect(found.chainNamed(8).known).toBe("「Bass ラック 1 チェーン 1 Dry」");
  expect(found.macroNamed(9).known).toBe("「Bass ラック 1 マクロ 1 Bite」");
});

test("what is not there has no name", () => {
  const all = [found.trackNamed(3), found.deviceNamed(1), found.rackNamed(1), found.chainNamed(1)];
  expect([...all, found.macroNamed(1), found.padNamed(1)].filter(({ known }) => known !== undefined)).toEqual([]);
});

test("letters that turn the line around are shown as marks", () => {
  expect(quoted("a\u202Eb")).toBe("「a⟨U+202E⟩b」");
});
