import { expect, test } from "vitest";
import { bus, clip, project, slotState, track } from "../test/fixtures";
import { clipClick, creatable, createClip, isSelected, openClip, openEmpty, opensBelow, slotsOf } from "./slots";
import { summaryOf } from "../test/summary";

const INTRO = { id: 1, name: "Intro" };
const DROP = { id: 2, name: "Drop" };
const BASS = track({ id: 10, clips: [clip({ id: 50 }), null] });
const RIFF = { scene: INTRO, clip: summaryOf(clip({ id: 50 })), number: 1 };
const EMPTY = { scene: DROP, clip: null, number: 2 };

test("a track's slots follow the scenes, each with its scene, its clip and the number to show", () => {
  expect(slotsOf(BASS, [INTRO, DROP])).toEqual([RIFF, EMPTY]);
  expect(slotsOf(BASS, [])).toEqual([]);
});

test("a return and a group have no slots, so nothing can be created in them", () => {
  for (const role of ["return", "group"] as const) {
    const room = bus(role);
    expect(slotsOf(room, [INTRO, DROP])).toEqual([]);
    expect(createClip({ track: room.id, scene: INTRO.id })(project({ tracks: [room] }))).toBeNull();
  }
});

test("one press on a slot launches a clip or stops a track, by id, and never creates one", () => {
  expect(clipClick(BASS, RIFF, [])).toEqual({
    command: { type: "clip_launch", track: { id: 10 }, scene: { clip: 50 } },
    select: true,
  });
  for (const active of [
    [slotState(10, 50)],
    [slotState(10, 50, "queued")],
    [slotState(10, 50, "stopping"), slotState(10, 51, "queued")],
  ]) {
    expect(clipClick(BASS, EMPTY, active)).toEqual({
      command: { type: "track_stop", track: { id: 10 } },
      select: false,
    });
  }
  // もう止まるのを待っている: 2 度めは、いますぐ。
  expect(clipClick(BASS, EMPTY, [slotState(10, 50, "stopping")])).toEqual({
    command: { type: "track_stop_now", track: { id: 10 } },
    select: false,
  });
  // 何も鳴っていなければ、選びもしない (行がずれて、2 打めが隣に当たらないように)。
  expect(clipClick(BASS, EMPTY, [])).toBeNull();
});

test("a clip is created only in a slot that is still empty when it is sent", () => {
  const song = project({ tracks: [BASS], scenes: [INTRO, DROP] });
  const at = { track: 10, scene: 2 };
  expect(createClip(at)(song)).toEqual({ type: "clip_set", track: { id: 10 }, scene: { id: 2 }, name: "Clip 2" });
  expect(createClip({ track: 10, scene: 1 })(song)).toBeNull();
  expect(createClip({ track: 11, scene: 2 })(song)).toBeNull();
  expect(createClip(at)(project({ tracks: [BASS], scenes: [INTRO] }))).toBeNull();
});

test("a double click creates only if the track was idle from its first press on that slot", () => {
  const active = [slotState(10, 50)];
  expect(creatable(creatable(null, EMPTY, [], 1), EMPTY, [], 2)).toBe(2);
  // 1 打めが止める操作だった: 2 打め・3 打めまでに止まっていても、作らない。
  const stopped = creatable(null, EMPTY, active, 1);
  expect(stopped).toBeNull();
  expect(creatable(creatable(stopped, EMPTY, [], 2), EMPTY, [], 3)).toBeNull();
  // 途中で鳴り始めた、別のスロット、クリップのあるスロット。
  expect(creatable(2, EMPTY, active, 2)).toBeNull();
  expect(creatable(1, EMPTY, [], 2)).toBeNull();
  expect(creatable(null, RIFF, [], 1)).toBeNull();
});

test("a slot is selected by the ids of its track and scene", () => {
  expect(isSelected({ track: 10, scene: 2 }, BASS, DROP)).toBe(true);
  expect(isSelected({ track: 10, scene: 1 }, BASS, DROP)).toBe(false);
  expect(isSelected({ track: 11, scene: 2 }, BASS, DROP)).toBe(false);
  expect(isSelected(null, BASS, DROP)).toBe(false);
});

test("the open clip is found by id wherever its track and scene now stand", () => {
  const selected = { track: 10, scene: 1 };
  const before = project({ tracks: [BASS, track({ id: 11 })], scenes: [INTRO, DROP] });
  expect(openClip(before, selected)).toEqual({ track: BASS, clip: summaryOf(clip({ id: 50 })) });
  // CLI が前にトラックを足した: 番号は 1 つずれるが、開いているのは同じクリップ。
  const shifted = project({ tracks: [track({ id: 12 }), BASS], scenes: [INTRO, DROP] });
  expect(openClip(shifted, selected)).toEqual({ track: BASS, clip: summaryOf(clip({ id: 50 })) });
  expect(openClip(before, null)).toBeNull();
});

test("nothing is open once the track, the scene or the clip is gone", () => {
  const selected = { track: 10, scene: 1 };
  // トラックが消えた: 同じ位置に別のトラックが来ても、それを開かない。
  const replaced = project({ tracks: [track({ id: 11, clips: [clip({ id: 51 }), null] })], scenes: [INTRO, DROP] });
  expect(openClip(replaced, selected)).toBeNull();
  expect(openClip(project({ tracks: [BASS], scenes: [DROP] }), selected)).toBeNull();
  const cleared = project({ tracks: [track({ id: 10, clips: [null, null] })], scenes: [INTRO, DROP] });
  expect(openClip(cleared, selected)).toBeNull();
});

const oneTrack = (role: "audio" | "track", first = false) =>
  project({ scenes: [INTRO, DROP], tracks: [track({ id: 10, role, clips: [first ? clip({ id: 50 }) : null, null] })] });

test("a sound can be put into an empty slot of an audio track, not of a note track", () => {
  const slot = { track: 10, scene: DROP.id };
  expect(openEmpty(oneTrack("audio"), slot)?.slot).toEqual(EMPTY);
  expect(openEmpty(oneTrack("track"), slot)).toBeNull();
});

test("the lower panel opens for a clip and for an empty slot of an audio track", () => {
  const empty = { track: 10, scene: DROP.id };
  expect(opensBelow(oneTrack("track", true), { track: 10, scene: INTRO.id })).toBe(true);
  expect(opensBelow(oneTrack("audio"), empty)).toBe(true);
  expect(opensBelow(oneTrack("track"), empty)).toBe(false);
  expect(opensBelow(oneTrack("audio"), null)).toBe(false);
});
