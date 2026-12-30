import { expect, test } from "vitest";
import type { PresetEntry, PresetReport } from "../types";
import { askOf, beforeSaving, doneTexts, stepOn, stillThere } from "./presetSteps";

const entry = (name: string, change: Partial<PresetEntry> = {}): PresetEntry => ({
  name,
  seen: `${name}-1`,
  state: "ready",
  kind: "device",
  devices: ["filter"],
  ...change,
});
/** しるしのないもの: 消すことも、置き換えることもできない。 */
function unmarked(own: PresetEntry): PresetEntry {
  const { seen: _, ...rest } = own;
  return rest;
}
const list = (...presets: PresetEntry[]): PresetReport => ({ folder: "/x", presets });
const WHAT = "デバイス · Filter";

test("a preset can be renamed or deleted when it is the user's own and can be read", () => {
  const shelf = list(
    entry("A"),
    unmarked(entry("factory:F")),
    unmarked(entry("Old", { state: "unreadable" })),
    entry("Mute", { state: "sound_missing" }),
  );
  expect(stepOn("delete", "A", shelf)).toEqual({ do: "delete", name: "A", seen: "A-1", what: WHAT });
  expect(stepOn("rename", "Mute", shelf)).toEqual({ do: "rename", name: "Mute", seen: "Mute-1", what: WHAT });
  expect(["factory:F", "Old", "none"].map((name) => stepOn("delete", name, shelf))).toEqual([null, null, null]);
});

test("a step ends when its preset is gone, cannot be read any more, or is another one that looks the same", () => {
  const step = { do: "delete", name: "A", seen: "A-1", what: WHAT } as const;
  expect(stillThere(step, list(entry("A")))).toBe(step);
  expect(stillThere(step, list(entry("a")))).toBeNull();
  expect(stillThere(step, list(entry("A", { seen: "A-2" })))).toBeNull();
  expect(stillThere(step, list(unmarked(entry("A", { state: "newer" }))))).toBeNull();
  expect(stillThere(step, null)).toBeNull();
  const naming = { do: "name" } as const;
  expect(stillThere(naming, list())).toBe(naming);
});

test("saving asks about a name that is there, refuses what may not be replaced, and leaves the rest to the app", () => {
  const shelf = list(
    entry("A"),
    unmarked(entry("Old", { state: "unreadable" })),
    unmarked(entry("New", { state: "newer" })),
  );
  expect(beforeSaving("A", shelf)).toEqual({ do: "replace", name: "A", seen: "A-1", what: WHAT });
  expect(beforeSaving("a", shelf)).toBeNull();
  expect(beforeSaving("B", shelf)).toBeNull();
  expect(beforeSaving("Old", shelf)).toContain("読めないもの");
  expect(beforeSaving("New", shelf)).toContain("新しい aoto のもの");
  expect(beforeSaving("factory:F", shelf)).toContain("aoto に入っているもの");
});

test.each(["replace", "delete"] as const)(
  "the question before a %s names the preset and starts on going back",
  (act) => {
    const { lines, buttons, escape } = askOf({ do: act, name: "A  B", seen: "1", what: WHAT });
    expect(lines.slice(0, 2)).toEqual(["A:空白×2:B", WHAT]);
    expect(lines.join("")).toContain("元には戻せません");
    expect(buttons.map(({ choice, primary }) => [choice, primary])).toEqual([
      ["back", true],
      ["go", false],
    ]);
    expect(escape).toBe("back");
  },
);

test("what was done is said, and what to know about it only when there is something", () => {
  expect(doneTexts({ did: "saved", name: "A", key_left_out: false })).toEqual(["「A」を保存しました"]);
  expect(doneTexts({ did: "saved", name: "A", key_left_out: true })[1]).toContain("鍵");
  expect(doneTexts({ did: "loaded", name: "factory:F", key_left_out: false })).toEqual(["「F」を当てました"]);
  const same = doneTexts({ did: "loaded", name: "F", key_left_out: true }, false);
  expect(same[0]).toContain("何も変わっていません");
  expect(same).toHaveLength(2);
  const [, envelopes, sidechain] = doneTexts({ did: "loaded", name: "F", key_left_out: true, envelopes_removed: 2 });
  expect(envelopes).toContain("2 本");
  expect(sidechain).toContain("鍵");
  expect(doneTexts({ did: "saved", name: "A", key_left_out: false, lfo_targets_left_out: 3 })[1]).toContain("3 個");
  expect(doneTexts({ did: "saved", name: "A", key_left_out: false, pad_chains_left_out: 2 })[1]).toContain("2 枚");
  expect(doneTexts({ did: "loaded", name: "F", key_left_out: false, lfo_targets_removed: 2 })[1]).toContain("2 個");
  expect(doneTexts({ did: "renamed", from: "A", to: "B" })).toEqual(["「A」を「B」にしました"]);
  expect(doneTexts({ did: "deleted", name: "A" })).toHaveLength(1);
  const left = { file: "a.wav", bytes: 10 };
  expect(doneTexts({ did: "deleted", name: "A", left_sounds: [{ ...left, state: "unused" }] })[1]).toContain(
    "ありません",
  );
  expect(doneTexts({ did: "deleted", name: "A", left_sounds: [{ ...left, state: "unknown" }] })[1]).toContain(
    "分かりません",
  );
  const second = { file: "b.wav", bytes: 20, state: "unused" } as const;
  const [, text] = doneTexts({ did: "deleted", name: "A", left_sounds: [{ ...left, state: "unused" }, second] });
  expect(text).toContain("2 個");
  expect(text).not.toContain("a.wav");
  expect(doneTexts({ did: "folder_set" })[0]).toContain("動かしていません");
});
