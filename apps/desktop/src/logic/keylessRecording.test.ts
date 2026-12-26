import { expect, test } from "vitest";
import { registryProblems } from "./keyGuard";
import { RECORDING } from "./keylessRecording";

test("recording can be done from the keyboard, and the rows are sound", () => {
  expect(registryProblems(RECORDING)).toEqual([]);
  expect(RECORDING.map(({ id }) => id)).toEqual(
    expect.arrayContaining([
      "record_start",
      "record_stop",
      "monitor_listen",
      "take_recover",
      "take_discard",
      "punch_range",
    ]),
  );
});
