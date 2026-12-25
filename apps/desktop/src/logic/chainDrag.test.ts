import { expect, test } from "vitest";
import { devicesOf, project, track } from "../test/fixtures";
import { commandOf } from "./action";
import { drop, hover, lift, liveChainDrag, type ChainDrag } from "./chainDrag";

const bass = track();
const { instrument, drive, crush, filter, gain } = devicesOf();
/** 見出しの高さ 20 px が並ぶ。 */
const BOXES = bass.devices.map((device, at) => ({ device: device.id, top: at * 20, bottom: at * 20 + 20 }));

function lifted(): ChainDrag {
  const drag = lift(gain, bass.devices);
  if (drag === null) throw new Error("not lifted");
  return drag;
}

/** 高さ `y` で離したときに送る Command。 */
const droppedAt = (y: number) => {
  const action = drop(hover(lifted(), y, BOXES));
  return action && commandOf(action, project({ tracks: [bass] }));
};

test("the source cannot be lifted", () => {
  expect(lift(instrument, bass.devices)).toBeNull();
});

test("the place is before the first device whose middle is below the pointer, never before the source", () => {
  expect(hover(lifted(), 25, BOXES).before).toBe(drive.id);
  expect(hover(lifted(), 35, BOXES).before).toBe(crush.id);
  expect(hover(lifted(), -50, BOXES).before).toBe(drive.id);
  expect(hover(lifted(), 500, BOXES).before).toBeNull();
});

test("dropping sends one move by id; without a move, or onto itself, nothing", () => {
  expect(droppedAt(35)).toEqual({ type: "device_move", track: { id: 10 }, device: { id: gain.id }, position: 3 });
  expect(drop(lifted())).toBeNull();
  expect(drop(hover(lifted(), 85, BOXES))).toBeNull();
});

test("the drag ends when the order of the chain changes, not when a value does", () => {
  const drag = lifted();
  expect(liveChainDrag(drag, track({ gain_db: 5 }).devices)).toBe(drag);
  expect(liveChainDrag(drag, [instrument, crush, drive, filter, gain])).toBeNull();
  expect(liveChainDrag(drag, [instrument, drive, crush, filter])).toBeNull();
  expect(liveChainDrag(drag, [...bass.devices, { ...gain, id: 77 }])).toBeNull();
  expect(liveChainDrag(null, bass.devices)).toBeNull();
});
