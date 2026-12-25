import { expect, test } from "vitest";
import { eqDevice } from "../test/deviceFixtures";
import { fullChain, track } from "../test/fixtures";
import { changed, grab, liveTurn, turnCommands, turned, undone, valuesOf, withTurn, type Turn } from "./turn";

const { gain } = fullChain();
const eq = eqDevice({ eq_bell1_hz: 500, eq_bell1_db: 0 });

function held(turn: Turn | null): Turn {
  if (turn === null) throw new Error("nothing was grabbed");
  return turn;
}
const grabGain = (pointer = 0) => held(grab("g1", gain, ["gain_db"], [pointer]));

test("grabbing changes nothing; moving sends absolute values", () => {
  const start = grabGain(0.4);
  expect(valuesOf(start)).toEqual([0]);
  expect(start.moved).toBe(false);
  // 範囲は 94 dB。0.1 動かすと 9.4 dB。
  const next = turned(start, [0.5], false);
  expect(valuesOf(next)).toEqual([9.4]);
  expect(next.moved).toBe(true);
  expect(changed(start, next)).toBe(true);
  expect(changed(next, turned(next, [0.5], false))).toBe(false);
  expect(turnCommands(track(), gain, next)).toEqual([
    { type: "device_set_param", track: { id: 10 }, device: { id: gain.id }, param: "gain_db", value: 9.4 },
  ]);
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
  expect(withTurn(eq, next)).toMatchObject({ eq_bell1_hz: 5000, eq_bell1_db: 12, eq_bell2_hz: 3000 });
  expect(withTurn(eq, null)).toBe(eq);
});

test("giving up goes back to the values it was grabbed at", () => {
  const next = turned(grabGain(), [0.3], false);
  expect(valuesOf(undone(next))).toEqual([0]);
});

test("late answers keep the drag alive; another value, another device or no device end it", () => {
  const first = turned(grabGain(), [0.1], false);
  const second = turned(first, [0.2], false);
  // アプリの答えは 1 つ前の値 (32-bit)。画面は手元の値のまま。
  expect(liveTurn(second, { ...gain, gain_db: Math.fround(9.4) })).toBe(second);
  expect(liveTurn(second, gain)).toBe(second);
  expect(liveTurn(second, { ...gain, gain_db: -20 })).toBeNull();
  expect(liveTurn(second, { ...gain, id: 999 })).toBeNull();
  const [missing] = track({ devices: [] }).devices;
  expect(liveTurn(second, missing)).toBeNull();
  // 別のパラメータが変わっても、続く。
  const bell = turned(held(grab("g", eq, ["eq_bell1_q"], [0])), [0.1], false);
  expect(liveTurn(bell, { ...eq, eq_bell2_db: 6 })).toBe(bell);
});

test("grabbing again before the last answer continues from the value on the screen", () => {
  const before = turned(grabGain(), [0.1], false);
  const again = held(grab("g2", gain, ["gain_db"], [0], before));
  expect(valuesOf(again)).toEqual([9.4]);
  // まだ届いていない前の答えが届いても、終わらない。
  expect(liveTurn(again, { ...gain, gain_db: 9.4 })).toBe(again);
  expect(liveTurn(again, gain)).toBe(again);
});

test("a parameter that is not a number, or not on the device, cannot be grabbed", () => {
  expect(grab("g", eq, ["eq_bell1"], [0])).toBeNull();
  expect(grab("g", gain, ["cutoff_hz"], [0])).toBeNull();
});
