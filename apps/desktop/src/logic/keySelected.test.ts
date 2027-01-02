import { expect, test } from "vitest";
import { clip, project, track, view } from "../test/fixtures";
import { commandsOf } from "./action";
import { SELECTED } from "./keySelected";
import type { Slot } from "./slots";

const song = project({ tracks: [track({ clips: [clip({ id: 40 }), null] })] });
const slotIn = (at: number): Slot | null =>
  song.scenes.slice(at, at + 1).map(({ id }) => ({ track: 10, scene: id }))[0] ?? null;

function sent(id: string, selected: Slot | null) {
  const actions = SELECTED.filter((row) => row.id === id).flatMap(({ produces }) =>
    produces.build({
      state: { view: view({ project: song }), selected, lifted: null },
      focus: { area: "grid", field: null, note: null, local: [] },
    }),
  );
  return actions.flatMap((action) => commandsOf(action, song));
}

test("nothing chosen, nothing sent", () => {
  expect(SELECTED.flatMap(({ id }) => sent(id, null))).toEqual([]);
});

test("the chosen slot says which clip, scene and track", () => {
  const at = slotIn(0);
  expect(sent("slot_click", at)).toEqual([{ type: "clip_launch", track: { id: 10 }, scene: { clip: 40 } }]);
  expect(sent("scene_launch", at)).toEqual([{ type: "scene_launch", scene: { id: at?.scene } }]);
  expect(sent("track_mute", at)).toMatchObject([{ type: "track_set_mute", track: { id: 10 }, muted: true }]);
  expect(sent("track_solo", at)).toMatchObject([{ type: "track_set_solo", soloed: true }]);
  expect(sent("track_off", at)).toMatchObject([{ type: "track_set_off", off: true }]);
  expect(sent("track_arm", at)).toMatchObject([{ type: "track_set_arm", armed: true }]);
});

test("an empty slot of a silent track does nothing, as a click does", () => {
  expect(sent("slot_click", slotIn(1))).toEqual([]);
});
