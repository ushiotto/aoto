import { expect, test } from "vitest";
import { commandOf, devicesOf, project, track } from "../test/fixtures";
import { chordDevice, scaleDevice } from "../test/deviceFixtures";
import type { Device, Track } from "../types";
import { drop, hover, lift, liveChainDrag, type ChainDrag } from "./chainDrag";

const bass = track();
const { instrument, drive, crush, filter, gain } = devicesOf();
/** 見出しの高さ 20 px が並ぶ。 */
const BOXES = bass.devices.map((device, at) => ({ device: device.id, top: at * 20, bottom: at * 20 + 20 }));

function lifted(): ChainDrag {
  const drag = lift(gain, bass);
  if (drag === null) throw new Error("not lifted");
  return drag;
}

/** 離したときに送る Command。 */
const moveOf = (drag: ChainDrag, on: Track) => {
  const action = drop(drag);
  return action && commandOf(action, project({ tracks: [on] }));
};
/** 高さ `y` で離したときに送る Command。 */
const droppedAt = (y: number) => moveOf(hover(lifted(), y, BOXES), bass);

const SCALE = scaleDevice();
const NOTED = track({ devices: [SCALE, chordDevice(), ...bass.devices] });

test("the source cannot be lifted", () => {
  expect(lift(instrument, bass)).toBeNull();
});

test("the place is before the first device whose middle is below the pointer, never before the source", () => {
  expect(hover(lifted(), 25, BOXES).before).toBe(drive.id);
  expect(hover(lifted(), 35, BOXES).before).toBe(crush.id);
  expect(hover(lifted(), -50, BOXES).before).toBe(drive.id);
  expect(hover(lifted(), 500, BOXES).before).toBeNull();
});

/** スケールとコードが音源の前にあるチェーンで、`device` を掴んで高さ `y` まで動かす。 */
function draggedAmongNotes(device: Device, y: number): ChainDrag {
  const boxes = NOTED.devices.map(({ id }, at) => ({ device: id, top: at * 20, bottom: at * 20 + 20 }));
  const drag = lift(device, NOTED);
  if (drag === null) throw new Error("not lifted");
  return hover(drag, y, boxes);
}

test("a note device stays before the source, and an effect behind it", () => {
  expect(draggedAmongNotes(SCALE, 500).before).toBe(instrument.id);
  expect(draggedAmongNotes(SCALE, -50).before).toBe(SCALE.id);
  expect(draggedAmongNotes(gain, -50).before).toBe(drive.id);
  expect(draggedAmongNotes(gain, 500).before).toBeNull();
  expect(moveOf(draggedAmongNotes(SCALE, 500), NOTED)).toMatchObject({ device: { id: SCALE.id }, position: 2 });
});

test("dropping sends one move by id; without a move, or onto itself, nothing", () => {
  expect(droppedAt(35)).toEqual({ type: "device_move", track: { id: 10 }, device: { id: gain.id }, position: 3 });
  expect(drop(lifted())).toBeNull();
  expect(drop(hover(lifted(), 85, BOXES))).toBeNull();
});

test("the drag ends when the order of the chain changes, not when a value does", () => {
  const drag = lifted();
  expect(liveChainDrag(drag, track({ gain_db: 5 }))).toBe(drag);
  expect(liveChainDrag(drag, { ...bass, devices: [instrument, crush, drive, filter, gain] })).toBeNull();
  expect(liveChainDrag(drag, { ...bass, devices: [instrument, drive, crush, filter] })).toBeNull();
  expect(liveChainDrag(drag, { ...bass, devices: [...bass.devices, { ...gain, id: 77 }] })).toBeNull();
  expect(liveChainDrag(null, bass)).toBeNull();
});
