import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { resolve } from "../test/defaultKeys";
import { LOCAL_OPS } from "./localOp";
import type { Area, KeyState } from "./keyPress";
import { PAD_KEYS, PADS } from "./keymapPads";

const STATE: KeyState = { view: view(), selected: null, lifted: null };
const press = (key: string, area: Area) =>
  resolve(
    { key, metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, repeat: false, isComposing: false },
    { area, field: null, note: null, local: LOCAL_OPS },
    STATE,
  )?.id;

test("the keys of the grid: moving, turning pages and taking a pad away", () => {
  const keys = ["ArrowRight", "ArrowLeft", "ArrowUp", "ArrowDown", "PageUp", "PageDown", "Delete", "Backspace"];
  expect(keys.map((key) => press(key, "pads"))).toEqual([
    "pad_right",
    "pad_left",
    "pad_up",
    "pad_down",
    "pads_higher",
    "pads_lower",
    "pad_remove",
    "pad_remove",
  ]);
  // 聞くのは、ほかの欄でも「確定する」の Enter。
  expect(press("Enter", "pads")).toBe("confirm");
});

test("they work nowhere else, and only taking away changes anything", () => {
  const ids = new Set<string | undefined>(PAD_KEYS.map(({ id }) => id));
  for (const area of ["chain", "grid", "browser"] as const)
    expect(["ArrowRight", "Delete", "PageUp"].filter((key) => ids.has(press(key, area)))).toEqual([]);
  expect(PAD_KEYS.filter(({ produces }) => produces.kind !== "ui").map(({ id }) => id)).toEqual(["pad_remove"]);
  expect(PADS.flatMap(({ chords }) => chords)).toEqual([]);
});
