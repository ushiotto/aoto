import { expect, test } from "vitest";
import { clip, project, track } from "../test/fixtures";
import { samplerDevice } from "../test/samplerFixture";
import { DRAG_THRESHOLD, type Pointing } from "./clipMoves";
import {
  arrivalMark,
  arrivalOf,
  droppedAt,
  foundOver,
  gripSound,
  isCarried,
  liveFound,
  type FoundHold,
} from "./foundDrag";

const KICK = { path: "/s/kick.wav", folder: "/s", seen: "k", bytes: 1 };
const SAMPLER = track({ id: 10, name: "Kit", devices: [samplerDevice(null)] });
const VOICE = track({ id: 12, name: "Voice", role: "audio", devices: [], clips: [null, clip({ id: 5 })] });
const SONG = project({ tracks: [SAMPLER, VOICE] });
const EMPTY = { track: 12, scene: 1 };
const FULL = { track: 12, scene: 2 };
const at = (x: number, over: Pointing["over"] = null): Pointing => ({ point: { x, y: 0 }, over, copying: false });
const carried = (over: FoundHold["over"]): FoundHold => ({ sound: KICK, document: "d", from: null, over });

test("a sound that can be used is gripped, and carried once the hand has moved", () => {
  expect(gripSound({ ...KICK, problem: "broken" }, "d", { x: 0, y: 0 })).toBeNull();
  expect(gripSound({ ...KICK, missing: true }, "d", { x: 0, y: 0 })).toBeNull();
  const hold = { ...carried(null), from: { x: 0, y: 0 } };
  expect(gripSound(KICK, "d", { x: 0, y: 0 })).toEqual(hold);
  expect(foundOver(hold, at(DRAG_THRESHOLD - 1, EMPTY))).toBe(hold);
  expect(isCarried(hold)).toBe(false);
  const moved = foundOver(hold, at(DRAG_THRESHOLD, EMPTY));
  expect(moved).toEqual(carried(EMPTY));
  expect(foundOver(moved, at(0, { ...EMPTY })), "同じところなら、同じもの").toBe(moved);
  expect(foundOver(moved, at(0, FULL))).toEqual(carried(FULL));
  expect(foundOver(moved, at(0))).toEqual(carried(null));
});

test("a hold ends with its document, its sound and the slot below", () => {
  const view = { document: "d", project: SONG };
  const hold = carried(EMPTY);
  expect(liveFound(hold, view, [KICK])).toBe(hold);
  expect(liveFound(hold, { ...view, document: "e" }, [KICK])).toBeNull();
  expect(liveFound(hold, view, [])).toBeNull();
  expect(liveFound(hold, view, [{ ...KICK, seen: "new" }])).toBeNull();
  expect(liveFound(hold, { ...view, project: project({ tracks: [SAMPLER] }) }, [KICK])).toBeNull();
});

test("the place is an empty slot of an audio track, or a sampler", () => {
  expect(arrivalOf(SONG, null, false)).toBeNull();
  expect(arrivalOf(SONG, { ...carried(null), from: { x: 0, y: 0 } }, false)).toBeNull();
  expect(arrivalOf(SONG, carried(null), false)).toMatchObject({ label: "", at: null, target: null });
  const slot = arrivalOf(SONG, carried(EMPTY), false);
  expect(slot).toMatchObject({ label: "＋ kick.wav", target: { what: "slot" } });
  expect(arrivalOf(SONG, carried(FULL), false)).toMatchObject({ target: null });
  const sampler = { what: "sampler", into: { type: "sampler", track: { id: 10 } } };
  expect(arrivalOf(SONG, carried({ track: 10, scene: 1 }), false)).toMatchObject({ target: sampler });
  const busy = arrivalOf(SONG, carried(EMPTY), true);
  expect(busy?.target).toBeNull();
  expect(busy?.words).toContain("前の取り込み");
});

test("only what was shown is done, and only the slot below is marked", () => {
  const slot = arrivalOf(SONG, carried(EMPTY), false);
  expect(droppedAt(slot, at(0, EMPTY))?.what).toBe("slot");
  expect(droppedAt(slot, at(0, FULL))).toBeNull();
  expect(droppedAt(null, at(0, EMPTY))).toBeNull();
  const marks = (over: FoundHold["over"]) =>
    SONG.scenes.slice(0, 2).map((scene) => arrivalMark(arrivalOf(SONG, carried(over), false), VOICE, scene));
  expect(marks(EMPTY)).toEqual(["landing", null]);
  expect(marks(FULL)).toEqual([null, "refused"]);
  expect(marks(null)).toEqual([null, null]);
});
