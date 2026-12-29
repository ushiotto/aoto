import { expect, test } from "vitest";
import { track } from "../test/fixtures";
import { macroOf } from "../test/rackFixtures";
import { drifted } from "./macroDrift";

const own = track();
const [, drive = 0, , filter = 0] = own.devices.map(({ id }) => id);
const PUSH = macroOf(90, [
  { device: drive, param: "drive_db", from: 0, to: 24 },
  { device: filter, param: "cutoff_hz", from: 8000, to: 200 },
]);
const put = (drive_db: number, cutoff_hz: number) => ({
  devices: own.devices.map((device) => {
    const values = new Map<number, object>([
      [drive, { drive_db }],
      [filter, { cutoff_hz }],
    ]);
    return Object.assign({}, device, values.get(device.id));
  }),
});
const driftAt = (value: number, db: number, hz: number) =>
  drifted(put(db, hz), { ...PUSH, value }).map(({ param }) => param);

test("a target has drifted when its stored value is not where the macro puts it", () => {
  expect(driftAt(0.5, 12, Math.sqrt(8000 * 200))).toEqual([]);
  // 32-bit に丸めた値は、ずれではない。
  expect(driftAt(0.1, Math.fround(2.4), Math.fround(8000 * 0.025 ** 0.1))).toEqual([]);
  expect(driftAt(0.5, 13, Math.sqrt(8000 * 200))).toEqual(["drive_db"]);
  expect(driftAt(0, 12, 200)).toEqual(["drive_db", "cutoff_hz"]);
});
