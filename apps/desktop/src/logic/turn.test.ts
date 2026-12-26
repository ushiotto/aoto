import { expect, test } from "vitest";
import { eqDevice } from "../test/deviceFixtures";
import { fullChain, project, track } from "../test/fixtures";
import type { Device } from "../types";
import type { KnobParam } from "./chain";
import { findKnobs } from "./knobs";
import { changed, grab as take, turned, undone, valuesOf, type Turn } from "./turn";

const { gain } = fullChain();
const eq = eqDevice({ eq_bell1_hz: 500, eq_bell1_db: 0 });

const grab = (grip: string, device: Device, params: readonly KnobParam[], pointer: readonly number[]) => {
  const knobs = findKnobs(project({ tracks: [track({ devices: [device] })] }), device.id);
  return knobs && take(grip, { owner: device.id, sound: null }, knobs, params, pointer);
};

function held(turn: Turn | null): Turn {
  if (turn === null) throw new Error("nothing was grabbed");
  return turn;
}
const grabGain = (pointer = 0) => held(grab("g1", gain, ["gain_db"], [pointer]));

test("grabbing changes nothing; moving gives absolute values", () => {
  const start = grabGain(0.4);
  expect(valuesOf(start)).toEqual([0]);
  // 範囲は 94 dB。0.1 動かすと 9.4 dB。
  const next = turned(start, [0.5], false);
  expect(valuesOf(next)).toEqual([9.4]);
  expect(changed(start, next)).toBe(true);
  expect(changed(next, turned(next, [0.5], false))).toBe(false);
});

test("the values come from where the drag began, so events that were skipped do not matter", () => {
  const start = grabGain();
  const straight = turned(start, [0.3], false);
  const wandering = turned(turned(turned(start, [0.1], false), [-0.2], false), [0.3], false);
  expect(valuesOf(wandering)).toEqual(valuesOf(straight));
});

test("fine moves a tenth as far, and switching to it does not jump", () => {
  const start = grabGain();
  const coarse = turned(start, [0.1], false);
  const switched = turned(coarse, [0.1], true);
  expect(valuesOf(switched)).toEqual([9.4]);
  expect(valuesOf(turned(switched, [0.2], true))).toEqual([10.34]);
  // 戻しても、そこから続く。
  expect(valuesOf(turned(turned(switched, [0.2], true), [0.3], false))).toEqual([19.7]);
});

test("a value the drag cannot choose is left alone on the axis that does not move", () => {
  const odd = eqDevice({ eq_bell1_hz: 1234.567, eq_bell1_db: 0 });
  const start = held(grab("g", odd, ["eq_bell1_hz", "eq_bell1_db"], [0.5, 0]));
  expect(valuesOf(turned(start, [0.5, 0.25], false))).toEqual([1234.567, 12]);
});

test("a handle moves both values of one band at once", () => {
  const start = held(grab("g", eq, ["eq_bell1_hz", "eq_bell1_db"], [0, 0]));
  const next = turned(start, [1 / 3, 0.25], false);
  expect(valuesOf(next)).toEqual([5000, 12]);
});

test("giving up goes back to the values it was grabbed at", () => {
  const next = turned(grabGain(), [0.3], false);
  expect(valuesOf(undone(next))).toEqual([0]);
});

test("a parameter that is not a number, or not on the device, cannot be grabbed", () => {
  expect(grab("g", eq, ["eq_bell1"], [0])).toBeNull();
  expect(grab("g", gain, ["cutoff_hz"], [0])).toBeNull();
});
