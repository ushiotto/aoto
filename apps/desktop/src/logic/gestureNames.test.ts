import { expect, test } from "vitest";
import { clipName, lfoName, lineName, placeName, fadeOf } from "./gestureNames";

const track = { id: 10 };

test("a clip is named by its ID, an empty slot by its scene", () => {
  expect(clipName({ clip: 30 })).toBe(30);
  expect(clipName({ id: 7 })).toBe("scene-7");
});

test("a line is named by its clip and target, a device value without the clip, a point by its number", () => {
  const scene = { clip: 30 };
  expect(
    lineName({ type: "envelope_set", track, scene, target: { type: "track_mix", param: "pan" }, points: [] }),
  ).toBe("line:30:pan:");
  expect(
    lineName({ type: "envelope_set", track, scene: "song", target: { type: "track_mix", param: "pan" }, points: [] }),
  ).toBe("line:song:pan:");
  const target = { type: "device_param", device: { id: 5 }, param: "gain_db" } as const;
  expect(lineName({ type: "envelope_set", track, scene, target, points: [] })).toBe("line:5:gain_db:");
  expect(lineName({ type: "envelope_move_point", track, scene, target, point: 2, beat: 1, value: 0 })).toBe(
    "line:5:gain_db:2",
  );
  const point = { beat: 2, value: 0, shape: "linear" } as const;
  expect(lineName({ type: "envelope_set_point", track, scene, target, point })).toBe("line:5:gain_db:@2");
});

test("an LFO is named by its ID, and its depth by the target too", () => {
  const lfo = { track, lfo: { id: 9 } };
  expect(lfoName({ type: "lfo_set_phase", ...lfo, phase: 0.1 })).toBe("lfo:9");
  expect(lfoName({ type: "lfo_set_depth", ...lfo, target: { type: "send_level", to: { id: 4 } }, depth: 0.1 })).toBe(
    "lfo:9:s4",
  );
});

test("a placement is named by its clip, or by its track and number; moving it and pulling its edges are two things", () => {
  const move = { type: "arrange_move", track, start: 0, to_track: null } as const;
  expect(placeName({ ...move, placement: { clip: 30 } })).toBe("place:30");
  expect(placeName({ ...move, placement: 2 })).toBe("place:10-2");
  expect(placeName({ type: "arrange_trim", track, placement: { clip: 30 }, start: 0, end: 4 })).toBe("span:30");
});

const fade = (fade_in: number | null, fade_out: number | null, clip = 7) =>
  fadeOf({ type: "arrange_fade", track: { id: 1 }, placement: { clip }, fade_in, fade_out });

test("each side of a fade is a gesture of its own, and both at once are none", () => {
  expect(fade(1, null)).toBe(fade(2, null));
  expect(new Set([fade(1, null), fade(null, 1), fade(1, null, 8), fade(1, 1)]).size).toBe(4);
  expect(fade(1, 1)).toBeNull();
});
