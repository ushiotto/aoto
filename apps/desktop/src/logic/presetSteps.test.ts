import { expect, test } from "vitest";
import type { PresetEntry, PresetReport } from "../types";
import { askOf, beforeSaving, doneTexts, stepOn, stillThere } from "./presetSteps";

const entry = (name: string, change: Partial<PresetEntry> = {}): PresetEntry => ({
  name,
  state: "ready",
  chain: false,
  devices: ["filter"],
  ...change,
});
const list = (...presets: PresetEntry[]): PresetReport => ({ folder: "/x", presets });
const WHAT = "デバイス · Filter";

test("a preset can be renamed or deleted when it is the user's own and can be read", () => {
  const shelf = list(
    entry("A"),
    entry("factory:F"),
    entry("Old", { state: "unreadable" }),
    entry("New", { state: "newer" }),
    entry("Mute", { state: "sound_missing" }),
  );
  expect(stepOn("delete", "A", shelf)).toEqual({ do: "delete", name: "A", what: WHAT });
  expect(stepOn("rename", "Mute", shelf)).toEqual({ do: "rename", name: "Mute", what: WHAT });
  expect(["factory:F", "Old", "New", "none"].map((name) => stepOn("delete", name, shelf))).toEqual([
    null,
    null,
    null,
    null,
  ]);
});

test("a step ends when its preset is gone, cannot be read any more, or holds something else", () => {
  const step = { do: "delete", name: "A", what: WHAT } as const;
  expect(stillThere(step, list(entry("A")))).toBe(step);
  expect(stillThere(step, list(entry("a")))).toBeNull();
  expect(stillThere(step, list(entry("A", { devices: ["delay"] })))).toBeNull();
  expect(stillThere(step, list(entry("A", { state: "newer" })))).toBeNull();
  expect(stillThere(step, null)).toBeNull();
  const naming = { do: "name" } as const;
  expect(stillThere(naming, list())).toBe(naming);
});

test("saving asks about a name that is there, refuses what may not be replaced, and leaves the rest to the app", () => {
  const shelf = list(entry("A"), entry("Old", { state: "unreadable" }), entry("New", { state: "newer" }));
  expect(beforeSaving("A", shelf)).toEqual({ do: "replace", name: "A", what: WHAT });
  expect(beforeSaving("a", shelf)).toBeNull();
  expect(beforeSaving("B", shelf)).toBeNull();
  expect(beforeSaving("Old", shelf)).toContain("読めないもの");
  expect(beforeSaving("New", shelf)).toContain("新しい aoto のもの");
  expect(beforeSaving("factory:F", shelf)).toContain("aoto に入っているもの");
});

test.each(["replace", "delete"] as const)(
  "the question before a %s names the preset and starts on going back",
  (act) => {
    const { lines, buttons, escape } = askOf({ do: act, name: "A", what: WHAT });
    expect(lines.slice(0, 2)).toEqual(["A", WHAT]);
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
  const [, envelopes, sidechain] = doneTexts({ did: "loaded", name: "F", key_left_out: true, envelopes_removed: 2 });
  expect(envelopes).toContain("2 本");
  expect(sidechain).toContain("鍵");
  expect(doneTexts({ did: "renamed", from: "A", to: "B" })).toEqual(["「A」を「B」にしました"]);
  expect(doneTexts({ did: "deleted", name: "A" })).toHaveLength(1);
  const left = { file: "a.wav", bytes: 10 };
  expect(doneTexts({ did: "deleted", name: "A", left_sound: { ...left, state: "unused" } })[1]).toContain("ありません");
  expect(doneTexts({ did: "deleted", name: "A", left_sound: { ...left, state: "unknown" } })[1]).toContain(
    "分かりません",
  );
  expect(doneTexts({ did: "folder_set" })[0]).toContain("動かしていません");
});
