import { expect, test } from "vitest";
import { isSeen, placeAt, placed, shareAt, slid, wheelTurn, widthOf, zoomed } from "./window";

const SEEN = { start: 8, end: 24 };
const LIMITS = { closest: 2, whole: 64 };
const wheel = { deltaX: 0, deltaY: 0, ctrlKey: false, metaKey: false, shiftKey: false };

test("a place and its share of the width are each other's inverse", () => {
  expect([shareAt(SEEN, 8), shareAt(SEEN, 12), shareAt(SEEN, 24)]).toEqual([0, 0.25, 1]);
  expect(placeAt(SEEN, shareAt(SEEN, 13.7))).toBeCloseTo(13.7);
  expect([isSeen(SEEN, 7.9), isSeen(SEEN, 8), isSeen(SEEN, 24), isSeen(SEEN, 24.1)]).toEqual([
    false,
    true,
    true,
    false,
  ]);
});

test("zooming keeps the place under the pointer and stops at both limits", () => {
  const near = zoomed(SEEN, 0.5, 0.25, LIMITS);
  expect(near).toEqual({ start: 10, end: 18 });
  expect(widthOf(zoomed(SEEN, 0.001, 0.5, LIMITS))).toBe(2);
  expect(zoomed(SEEN, 100, 0.5, LIMITS)).toEqual({ start: 0, end: 64 });
  const whole = { start: 0, end: 64 };
  expect(zoomed(whole, 2, 0.5, LIMITS)).toBe(whole);
  // 全体が、いちばん拡大した幅より短くても、はみ出さない。
  expect(zoomed({ start: 0, end: 1 }, 0.5, 0.5, { closest: 2, whole: 1 })).toEqual({ start: 0, end: 1 });
});

test("sliding and placing stay inside the whole", () => {
  expect(slid(SEEN, 0.5, 64)).toEqual({ start: 16, end: 32 });
  expect(slid(SEEN, 9, 64)).toEqual({ start: 48, end: 64 });
  expect(slid(SEEN, -9, 64)).toEqual({ start: 0, end: 16 });
  expect(placed(60, 16, 64)).toEqual({ start: 48, end: 64 });
});

test("a wheel zooms with Command or a pinch, slides across, and leaves up and down to the box", () => {
  expect(wheelTurn({ ...wheel, deltaY: 100, metaKey: true }, 800)).toEqual({ zoom: 2 ** 0.5 });
  expect(wheelTurn({ ...wheel, deltaY: -30, ctrlKey: true }, 800)).toEqual({ zoom: 2 ** -0.5 });
  expect(wheelTurn({ ...wheel, deltaX: 80 }, 800)).toEqual({ slide: 0.1 });
  expect(wheelTurn({ ...wheel, deltaY: 80, shiftKey: true }, 800)).toEqual({ slide: 0.1 });
  expect(wheelTurn({ ...wheel, deltaY: 80 }, 800)).toBeNull();
  expect(wheelTurn({ ...wheel, deltaX: 80 }, 0)).toBeNull();
});
