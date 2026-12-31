import { expect, test } from "vitest";
import { audioClip, BREAK, loops } from "../test/clipFixtures";
import { clip, project, slotState, track, view } from "../test/fixtures";
import { noteRecording } from "../test/recordingScene";
import { sameLook, slotLook, type SlotScene } from "./slotLook";
import { slotsOf } from "./slots";

const BASS = track({ clips: [clip({ id: 50, name: "Riff" }), null] });
const LOOPS = loops([audioClip({ id: 51 }), null]);
const SONG = project({ tracks: [BASS, LOOPS], assets: [BREAK] });
const lookOf = (row: number, change: Partial<SlotScene> = {}) => {
  const scene: SlotScene = {
    view: view({ project: SONG }),
    track: BASS,
    active: [],
    moving: false,
    selected: null,
    carrying: { carry: null, markAt: () => null, labelAt: () => "" },
    ...change,
  };
  const slot = slotsOf(scene.track, SONG.scenes)[row];
  if (slot === undefined) throw new Error("no slot");
  return slotLook(scene, slot);
};

test("a slot shows its clip, or that it is empty", () => {
  expect(lookOf(0)).toMatchObject({
    classes: "clip",
    label: "Bass シーン1 Riff",
    name: "Riff",
    sign: "▶",
    sound: null,
  });
  expect(lookOf(1)).toMatchObject({ classes: "clip empty", label: "Bass シーン2 空", name: null });
});

test("a slot says what sounds, waits, is chosen and is recorded into", () => {
  const playing = lookOf(0, { active: [slotState(10, 50)], moving: true, selected: { track: 10, scene: 1 } });
  expect(playing).toMatchObject({ classes: "clip playing moving selected", sign: "▶", selected: true });
  expect(lookOf(0, { active: [slotState(10, 50, "queued")] })).toMatchObject({ classes: "clip queued", sign: "◷" });
});

test("a slot with a sound knows which part of it to draw", () => {
  expect(lookOf(0, { track: LOOPS }).sound).toEqual({ asset: 70, sha256: "a", ready: false, from: 0, to: 1 });
});

test("a look is the same when every value is, whatever objects it was made from", () => {
  const again = structuredClone(SONG);
  expect(sameLook(lookOf(0), lookOf(0, { view: view({ project: again, revision: 9 }) }))).toBe(true);
  expect(sameLook(lookOf(0, { track: LOOPS }), lookOf(0, { track: LOOPS }))).toBe(true);
  expect(sameLook(lookOf(0), lookOf(0, { selected: { track: 10, scene: 1 } }))).toBe(false);
  const cut = loops([
    { ...audioClip({ id: 51 }), audio: { ...audioClip({ id: 51 }).audio, region: { start: 0, end: 9 } } },
  ]);
  expect(sameLook(lookOf(0, { track: LOOPS }), lookOf(0, { track: cut }))).toBe(false);
  expect(sameLook(lookOf(0, { track: LOOPS }), { ...lookOf(0, { track: LOOPS }), sound: null })).toBe(false);
});

/** Bass の `scene` に、弾いた音を録っている。 */
const into = (scene: number) => ({
  view: view({ project: SONG, note_recording: noteRecording({ track: 10, scene }) }),
});

test("a slot into which notes are played is marked, empty or not", () => {
  expect(lookOf(1, into(2))).toMatchObject({ classes: "clip empty recording", label: "Bass シーン2 録音中" });
  expect(lookOf(0, into(1))).toMatchObject({ classes: "clip recording", label: "Bass シーン1 Riff 録音中" });
  expect(lookOf(0, into(2)).recording).toBe(false);
});
