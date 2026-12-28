import { expect, test } from "vitest";
import { wheelChange, type WheelMove } from "./waveWheel";
import type { WaveWindow } from "./waveWindow";

const SEEN: WaveWindow = { start: 12_000, end: 24_000, frames: 48_000 };
const turned = (move: Partial<WheelMove>, share = 0.5, width = 480) =>
  wheelChange({ deltaX: 0, deltaY: 0, ctrlKey: false, metaKey: false, shiftKey: false, ...move }, share, width)?.(SEEN);

test("a pinch or ⌘ and the wheel zoom around the pointer, upwards to come closer", () => {
  expect(turned({ deltaY: -30, ctrlKey: true }, 0)).toEqual({ ...SEEN, end: 12_000 + 12_000 * 2 ** -0.5 });
  expect(turned({ deltaY: -100, metaKey: true }, 0)).toEqual({ ...SEEN, end: 12_000 + 12_000 * 2 ** -0.5 });
  expect(turned({ deltaY: 30, ctrlKey: true }, 0)?.end).toBeCloseTo(12_000 + 12_000 * 2 ** 0.5);
  // 目盛りの大きいホイールでも、1 度に進むのは決まった分まで。
  expect(turned({ deltaY: -9000, metaKey: true }, 0)).toEqual(turned({ deltaY: -100, metaKey: true }, 0));
  expect(turned({ deltaY: 9000, ctrlKey: true }, 0)).toEqual(turned({ deltaY: 30, ctrlKey: true }, 0));
});

test("across, or with ⇧, it slides by as much as the hand moved", () => {
  const slid = { start: 18_000, end: 30_000, frames: 48_000 };
  expect(turned({ deltaX: 240, deltaY: 20 })).toEqual(slid);
  expect(turned({ deltaX: 240, shiftKey: true })).toEqual(slid);
  expect(turned({ deltaY: 240, shiftKey: true })).toEqual(slid);
});

test("the wheel up and down is left to the panel", () => {
  expect(turned({ deltaY: 100 })).toBeUndefined();
  expect(turned({ deltaX: 20, deltaY: 100 })).toBeUndefined();
  expect(turned({ deltaX: 20 }, 0.5, 0)).toBeUndefined();
  expect(turned({})).toBeUndefined();
});
