import { expect, test } from "vitest";
import { project, track } from "../test/fixtures";
import { chainOfRack, macroOf, rackOf } from "../test/rackFixtures";
import { turnedBy } from "./macroMarks";

const [, drive = 0, , filter = 0] = track().devices.map(({ id }) => id);

test("every knob a macro turns is known by the name of its part", () => {
  const push = macroOf(90, [{ device: drive, param: "drive_db", from: 0, to: 24 }], { name: "Push" });
  const second = macroOf(91, [{ device: filter, param: "resonance", from: 0, to: 1 }]);
  const rack = { ...rackOf(70, chainOfRack(71, [drive, filter])), macros: [push, second] };
  const marks = turnedBy(project({ tracks: [track({ racks: [rack] })] }));
  expect([...marks]).toEqual([
    [`device_param/id:10/id:${drive}/drive_db`, "Push"],
    [`device_param/id:10/id:${filter}/resonance`, "M2"],
  ]);
  expect(turnedBy(project()).size).toBe(0);
});
