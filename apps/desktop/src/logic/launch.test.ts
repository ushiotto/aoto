import { expect, test } from "vitest";
import type { SlotState } from "../types";
import { clip, playhead, slotState, track, view } from "../test/fixtures";
import {
  activeSlots,
  clipProgress,
  clipQuantizeOf,
  originOf,
  percent,
  phaseOf,
  setClipMode,
  setClipQuantize,
  setEmptySlots,
  setQuantize,
  slotClasses,
} from "./launch";
import { summaryOf } from "../test/summary";

const BASS = track({ id: 10 });
const RIFF = summaryOf(clip({ id: 50 }));
const AT = { track: 10, clip: 50 };

test("the settings become commands that name the clip by id", () => {
  expect(setQuantize("two_bars")).toEqual({ type: "launch_set_quantize", quantize: "two_bars" });
  expect(setEmptySlots("leave")).toEqual({ type: "launch_set_empty_slots", empty_slots: "leave" });
  const target = { track: { id: 10 }, scene: { clip: 50 } };
  expect(setClipMode(AT, "toggle")).toEqual({ type: "clip_set_launch_mode", ...target, mode: "toggle" });
  expect(setClipQuantize(AT, "none")).toEqual({ type: "clip_set_launch_quantize", ...target, quantize: "none" });
  expect(setClipQuantize(AT, "song")).toEqual({ type: "clip_set_launch_quantize", ...target, quantize: null });
  expect(clipQuantizeOf({ mode: "trigger", quantize: null })).toBe("song");
  expect(clipQuantizeOf({ mode: "trigger", quantize: "none" })).toBe("none");
});

test("a slot shows what the audio thread reported, and a relaunch shows as queued", () => {
  const now = view({ playhead: playhead({ slots: [slotState(10, 50), slotState(11, 51, "stopping")] }) });
  expect(activeSlots(now, BASS)).toEqual([slotState(10, 50)]);
  expect(activeSlots(view(), BASS)).toEqual([]);
  expect(phaseOf([slotState(10, 50)], RIFF)).toBe("playing");
  expect(phaseOf([slotState(10, 50), slotState(10, 50, "queued")], RIFF)).toBe("queued");
  expect(phaseOf([slotState(10, 50, "stopping")], summaryOf(clip({ id: 51 })))).toBeNull();
  expect(phaseOf([], null)).toBeNull();
  expect(slotClasses([slotState(10, 50), slotState(10, 50, "queued")], RIFF)).toBe(" queued sounding");
  expect(slotClasses([slotState(10, 51), slotState(10, 50, "queued")], RIFF)).toBe(" queued");
  expect(slotClasses([slotState(10, 50)], RIFF)).toBe(" playing");
  expect(slotClasses([], null)).toBe("");
});

const at = (...slots: SlotState[]) => view({ playhead: playhead({ slots }) });

test("only a sounding clip has an origin", () => {
  expect(originOf(at({ ...slotState(10, 50), origin: 6 }), 10, 50)).toBe(6);
  expect(originOf(at({ ...slotState(10, 50, "stopping"), origin: 2 }), 10, 50)).toBe(2);
  expect(originOf(at(slotState(10, 50, "queued")), 10, 50)).toBeNull();
  expect(originOf(at(slotState(11, 50)), 10, 50)).toBeNull();
  expect(originOf(view(), 10, 50)).toBeNull();
});

test("a clip counts from its own launch, also when the song has gone back before it", () => {
  expect(clipProgress(6, 6, 4)).toBe(0);
  expect(clipProgress(9, 6, 4)).toBe(0.75);
  expect(clipProgress(11, 6, 4)).toBe(0.25);
  expect(clipProgress(5, 6, 4)).toBe(0.75);
  expect(percent(0.25)).toBe("25.0%");
  expect(percent(0.99999)).toBe("99.9%");
});
