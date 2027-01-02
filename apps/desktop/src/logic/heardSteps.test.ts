import { expect, test } from "vitest";
import { project, track, view } from "../test/fixtures";
import { EMPTY_HAND } from "./hand";
import { madeFrom, UNMOVED, type Heard } from "./heardSteps";
import { stepMaster, stepMix } from "./mixer";
import { UNDO } from "./trackCommands";

const seen = view({ project: project({ tracks: [track()] }) });
const lined: Heard = { ...UNMOVED, numberAt: () => (name) => (name === "master_volume" ? -20 : null) };
const made = (heard: Heard) => madeFrom(() => EMPTY_HAND, heard);

test("a step starts from the heard value of its own target", () => {
  expect(made(lined)(stepMaster(1), seen.project, seen)).toEqual([{ type: "master_set_volume", volume_db: -19 }]);
  expect(made(UNMOVED)(stepMaster(1), seen.project, seen)).toEqual([{ type: "master_set_volume", volume_db: 1 }]);
  expect(made(lined)(stepMix(track(), "volume_db", 1), seen.project, seen)).toMatchObject([{ value: 1 }]);
});

test("any other action is made as it is", () => {
  expect(made(lined)(UNDO, seen.project, seen)).toEqual([UNDO]);
});
