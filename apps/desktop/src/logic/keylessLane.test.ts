import { expect, test } from "vitest";
import { registryProblems } from "./keyGuard";
import { LANES } from "./keylessLane";

test("everything the lane does with the pointer names a way from the keyboard", () => {
  expect(registryProblems(LANES)).toEqual([]);
  expect(LANES.map(({ id }) => id)).toEqual(
    expect.arrayContaining(["envelope_draw", "envelope_add", "envelope_value", "envelope_shape", "envelope_clear"]),
  );
});
