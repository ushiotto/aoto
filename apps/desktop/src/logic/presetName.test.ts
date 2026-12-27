import { expect, test } from "vitest";
import { isFactory, labelOf, shownName } from "./presetName";

test("blanks that the screen would swallow or that look like others are marked, one blank between letters is not", () => {
  const shown = ["A B", "A  B", "A   B", "A\u00A0B", "A\u3000B", "A \u00A0B", "A\u00A0\u00A0B", " A", "A ", "低音 1"];
  expect(shown.map((name) => shownName(name))).toEqual([
    "A B",
    "A:空白×2:B",
    "A:空白×3:B",
    "A:U+00A0:B",
    "A:U+3000:B",
    "A:空白×1+U+00A0:B",
    "A:U+00A0×2:B",
    ":空白×1:A",
    "A:空白×1:",
    "低音 1",
  ]);
  // 名前にできないものも、一覧には出る。
  expect(shownName("a\nb\u202Ec")).toBe("a:U+000A:b:U+202E:c");
});

test("the mark of aoto's own presets is not a part of the name", () => {
  expect(labelOf("factory:Deep  Kick")).toBe("Deep  Kick");
  expect(shownName("factory:Deep  Kick")).toBe("Deep:空白×2:Kick");
  expect([isFactory("factory:A"), isFactory("A")]).toEqual([true, false]);
});
