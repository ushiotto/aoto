import { expect, test } from "vitest";
import { OPERATIONS } from "./keymap";
import { BROWSER_KEYS } from "./keymapBrowser";
import { PART_KEYS } from "./keymapParts";

test("the keys of a part work in that part only", () => {
  const areas = new Set(PART_KEYS.flatMap((row) => row.areas));
  expect([...areas].toSorted()).toEqual(["browser", "lane", "warp"]);
});

test("every operation that repeats is relative or local, never a file action", () => {
  const repeating = OPERATIONS.filter((operation) => operation.repeat).map((operation) => operation.id);
  expect(repeating).toEqual([
    "undo",
    "redo",
    "slot_select",
    "note_nudge",
    "envelope_step",
    "envelope_step_fine",
    "envelope_next",
    "envelope_previous",
    "envelope_extend",
    "envelope_extend_back",
    "warp_marker_step",
    "warp_marker_step_fine",
    "warp_marker_hop",
    "warp_marker_next",
    "warp_marker_previous",
    ...BROWSER_KEYS.map(({ id }) => id),
    "param_step",
    "param_step_fine",
    "device_shift",
    "focus_next",
    "focus_previous",
  ]);
});
