import { expect, test } from "vitest";
import { OPERATIONS } from "./keymap";
import { PART_KEYS, PARTS } from "./keymapParts";

test("the keys of a part work in that part only", () => {
  const areas = new Set(PART_KEYS.flatMap((row) => row.areas));
  expect([...areas].toSorted()).toEqual(["browser", "clip", "lane", "lfo", "line", "pads", "slice", "table", "warp"]);
});

test("every operation that repeats is relative or local, never a file action", () => {
  const repeating = OPERATIONS.filter((operation) => operation.repeat).map((operation) => operation.id);
  expect(repeating).toEqual([
    "undo",
    "redo",
    "slot_select",
    "track_next",
    "track_previous",
    "track_move",
    "scene_next",
    "scene_previous",
    "scene_move",
    "song_zoom_in",
    "song_zoom_out",
    "song_half_back",
    "song_half_next",
    "song_pick",
    "song_line_back",
    "song_line_next",
    "placement_step",
    "placement_end",
    "placement_start",
    "placement_fade_in",
    "placement_fade_out",
    "note_nudge",
    "note_octave",
    "note_louder",
    "note_louder_ten",
    "envelope_step",
    "envelope_step_fine",
    "envelope_bend",
    "envelope_bend_fine",
    "envelope_next",
    "envelope_previous",
    "envelope_extend",
    "envelope_extend_back",
    "wave_zoom_in",
    "wave_zoom_out",
    "warp_marker_step",
    "warp_marker_step_fine",
    "warp_marker_hop",
    "warp_marker_next",
    "warp_marker_previous",
    "slice_step",
    "slice_step_fine",
    "slice_hop",
    "slice_next",
    "slice_previous",
    "table_range_step",
    "table_range_fine",
    "lfo_step",
    "lfo_step_fine",
    "sound_next",
    "sound_previous",
    "sound_next_page",
    "sound_previous_page",
    "pad_right",
    "pad_left",
    "pad_up",
    "pad_down",
    "pads_higher",
    "pads_lower",
    "param_step",
    "param_step_fine",
    "device_shift",
    "device_cross",
    "focus_next",
    "focus_previous",
  ]);
});

test("every row of the parts with a panel of their own has one name, and only the keyed ones have chords", () => {
  const ids = [...PART_KEYS, ...PARTS].map(({ id }) => id);
  expect(new Set(ids).size).toBe(ids.length);
  expect(ids).toEqual(expect.arrayContaining(["envelope_step", "warp_marker_remove", "lfo_step", "lfo_add"]));
  expect(PART_KEYS.filter(({ chords }) => chords.length === 0)).toEqual([]);
});
