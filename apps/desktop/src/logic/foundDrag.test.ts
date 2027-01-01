import { expect, test } from "vitest";
import { clip, project, track } from "../test/fixtures";
import { samplerDevice } from "../test/samplerFixture";
import { DRAG_THRESHOLD, type Pointing } from "./clipMoves";
import { drumTrack, padOn } from "../test/padFixture";
import {
  arrivalMark,
  arrivalOf,
  droppedAt,
  foundOver,
  gripSound,
  isCarried,
  liveFound,
  padLanding,
  sourceLanding,
  type FoundHold,
} from "./foundDrag";

const KICK = { path: "/s/kick.wav", folder: "/s", seen: "k", bytes: 1 };
const SAMPLER = track({ id: 10, name: "Kit", devices: [samplerDevice(null)] });
const VOICE = track({ id: 12, name: "Voice", role: "audio", devices: [], clips: [null, clip({ id: 5 })] });
const SONG = project({ tracks: [SAMPLER, VOICE] });
const EMPTY = { track: 12, scene: 1 };
const FULL = { track: 12, scene: 2 };
const at = (x: number, over: Pointing["over"] = null): Pointing => ({ point: { x, y: 0 }, over, copying: false });
const carried = (over: FoundHold["over"], pad: FoundHold["pad"] = null): FoundHold => ({
  sound: KICK,
  document: "d",
  from: null,
  source: null,
  over,
  pad,
});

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

test("a sound carried to a wavetable becomes its table", () => {
  const synth = { ...SAMPLER, devices: [samplerDevice(null, { instrument: "wavetable" })] };
  const arrival = arrivalOf(project({ tracks: [synth] }), carried({ track: 10, scene: 1 }), false);
  expect(arrival).toMatchObject({
    label: "ウェーブテーブル ← kick.wav",
    target: { what: "table", into: { type: "table", track: { id: 10 } } },
  });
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

test("a sound carried over a pad lands on what is shown there, and only there", () => {
  const drums = project({ tracks: [{ ...drumTrack([padOn(1, 36, null, { name: "Kick" })]), id: 13 }] });
  const kick = { track: 13, note: 36, pad: 1 };
  const free = { track: 13, note: 37, pad: null };
  const over = (pad: FoundHold["pad"]): Pointing => ({ ...at(0), pad });
  const held = foundOver(carried(null), over(kick));
  expect(held).toEqual(carried(null, kick));
  expect(foundOver(held, over({ ...kick })), "同じところなら、同じもの").toBe(held);
  const arrival = arrivalOf(drums, held, false);
  expect(arrival?.target?.into).toEqual({ type: "pad", track: { id: 13 }, pad: { id: 1 } });
  expect(padLanding(arrival)).toEqual({ place: kick, isRefused: false });
  expect(droppedAt(arrival, over(kick))).toBe(arrival?.target);
  expect([droppedAt(arrival, over(free)), droppedAt(arrival, at(0)), padLanding(null)]).toEqual([null, null, null]);
  expect(arrivalOf(drums, carried(null, free), false)?.target?.into).toMatchObject({ type: "new_pad", note: 37 });
  expect(padLanding(arrivalOf(drums, held, true))?.isRefused, "前の取り込みが終わるまで").toBe(true);
  // 見せていたパッドが消えたら、掴んでいるものも終わる。
  const now = { document: "d", project: project({ tracks: [{ ...drumTrack([]), id: 13 }] }) };
  expect(liveFound(held, now, [KICK])).toBeNull();
  expect(liveFound(carried(null, free), now, [KICK])).not.toBeNull();
});

test("a sound carried over the open face of a source replaces its sound, and only while it takes one", () => {
  const over = (source: number | null): Pointing => ({ ...at(0), source });
  const held = foundOver(carried(null), over(10));
  expect(held).toEqual({ ...carried(null), source: 10 });
  expect(foundOver(held, over(10)), "同じところなら、同じもの").toBe(held);
  expect(foundOver(held, over(null))).toEqual(carried(null));
  const arrival = arrivalOf(SONG, held, false);
  expect(arrival?.target?.into).toEqual({ type: "sampler", track: { id: 10 } });
  expect(sourceLanding(arrival)).toEqual({ track: 10, label: "サンプラー ← kick.wav", isRefused: false });
  expect(droppedAt(arrival, over(10))).toBe(arrival?.target);
  expect([droppedAt(arrival, over(11)), droppedAt(arrival, over(null)), sourceLanding(null)]).toEqual([
    null,
    null,
    null,
  ]);
  // スロットの上なら、音源の印は付かない。逆も同じ。
  expect(sourceLanding(arrivalOf(SONG, carried(EMPTY), false))).toBeNull();
  expect(droppedAt(arrivalOf(SONG, carried(EMPTY), false), { ...at(0, EMPTY), source: 10 })).toBeNull();
  // 前の取り込みが終わるまでは、置けないわけを、その場所に書く。
  const waiting = sourceLanding(arrivalOf(SONG, held, true));
  expect(waiting?.isRefused).toBe(true);
  expect(waiting?.label).toContain("前の取り込み");
  // 音源が、音の入らないものに替わったら、終わる。
  const saw = { ...SAMPLER, devices: [samplerDevice(null, { instrument: "saw" })] };
  expect(liveFound(held, { document: "d", project: SONG }, [KICK])).toBe(held);
  expect(liveFound(held, { document: "d", project: project({ tracks: [saw, VOICE] }) }, [KICK])).toBeNull();
});
