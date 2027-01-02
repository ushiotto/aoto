// スロットの分からないトラックがあるあいだの、途中のもの: 捨てない。
import { expect, test } from "vitest";
import { holding, stillOn } from "../logic/held";
import { setKnob, settled } from "../logic/knobAction";
import { isThere } from "../logic/knobs";
import { clipKey } from "../logic/owner";
import { liveLines } from "../logic/sliceLines";
import type { View } from "../types";
import { project } from "./fixtures";
import { changedIn, heldLines } from "./sliceLinesFixture";
import { SONG, unread } from "./unreadSlots";

test("a value of a clip that is being turned is kept, and not called a turn at the end of the range", () => {
  const short = unread(SONG, 90);
  const held = holding(SONG, clipKey(51));
  expect([isThere(short, held.owner), stillOn(held, ["clip_gain_db"], short)]).toEqual([true, true]);
  const gone = project();
  expect([isThere(gone, held.owner), stillOn(held, ["clip_gain_db"], gone)]).toEqual([false, false]);
  expect(settled(setKnob(held, "clip_gain_db", -3), short)).toEqual({ setting: null, otherwise: null });
});

test("the lines drawn to slice a clip are kept until it is known that the clip changed", () => {
  const held = new Map([[51, heldLines([0, 6000, 30_000])]]);
  const now = changedIn({});
  expect(now.project.tracks.map(({ id }) => id)).toContain(90);
  const short: View = { ...now, project: unread(now.project, 90) };
  expect(liveLines(held, short)).toBe(held);
  expect(liveLines(held, { ...short, document: "b.1" })).toBeNull();
  expect(liveLines(held, changedIn({ start: 100 }))).toBeNull();
});
