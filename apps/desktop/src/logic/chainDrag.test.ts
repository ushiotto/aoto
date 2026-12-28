import { expect, test } from "vitest";
import { commandOf, devicesOf, project, track } from "../test/fixtures";
import { chainOfRack, rackOf } from "../test/rackFixtures";
import { chordDevice, compressorDevice, scaleDevice } from "../test/deviceFixtures";
import type { Device, Track } from "../types";
import { drop, hover, lift, liveChainDrag, type ChainDrag, type LineBox } from "./chainDrag";

const bass = track();
const { instrument, drive, crush, filter, gain } = devicesOf();
/** 見出しの高さ 20 px が並ぶ。 */
const BOXES = bass.devices.map((device, at) => ({ device: device.id, top: at * 20, bottom: at * 20 + 20, lanes: [] }));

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
  expect(hover(lifted(), 25, BOXES).to?.before).toBe(drive.id);
  expect(hover(lifted(), 35, BOXES).to?.before).toBe(crush.id);
  expect(hover(lifted(), -50, BOXES).to?.before).toBe(drive.id);
  expect(hover(lifted(), 500, BOXES).to?.before).toBeNull();
});

/** スケールとコードが音源の前にあるチェーンで、`device` を掴んで高さ `y` まで動かす。 */
function draggedAmongNotes(device: Device, y: number): ChainDrag {
  const boxes = NOTED.devices.map(({ id }, at) => ({ device: id, top: at * 20, bottom: at * 20 + 20, lanes: [] }));
  const drag = lift(device, NOTED);
  if (drag === null) throw new Error("not lifted");
  return hover(drag, y, boxes);
}

test("a note device stays before the source, and an effect behind it", () => {
  expect(draggedAmongNotes(SCALE, 500).to?.before).toBe(instrument.id);
  expect(draggedAmongNotes(SCALE, -50).to?.before).toBe(SCALE.id);
  expect(draggedAmongNotes(gain, -50).to?.before).toBe(drive.id);
  expect(draggedAmongNotes(gain, 500).to?.before).toBeNull();
  expect(moveOf(draggedAmongNotes(SCALE, 500), NOTED)).toMatchObject({ device: { id: SCALE.id }, position: 2 });
});

test("dropping sends one move by id; without a move, or onto itself, nothing", () => {
  expect(droppedAt(35)).toEqual({ type: "device_move", track: { id: 10 }, device: { id: gain.id }, position: 3 });
  expect(drop(lifted())).toBeNull();
  expect(droppedAt(85)).toBeNull();
});

test("the drag ends when the order of the chain changes, not when a value does", () => {
  const drag = lifted();
  expect(liveChainDrag(drag, track({ gain_db: 5 }))).toBe(drag);
  expect(liveChainDrag(drag, { ...bass, devices: [instrument, crush, drive, filter, gain] })).toBeNull();
  expect(liveChainDrag(drag, { ...bass, devices: [instrument, drive, crush, filter] })).toBeNull();
  expect(liveChainDrag(drag, { ...bass, devices: [...bass.devices, { ...gain, id: 77 }] })).toBeNull();
  expect(liveChainDrag(null, bass)).toBeNull();
});

/** 音源、[歪み、クラッシャー | 空]、フィルター、音量。ラックの見出しは 20 から 30、2 本めはたたんである。 */
const RACKED: Track = track({ racks: [rackOf(70, chainOfRack(71, [drive.id, crush.id]), chainOfRack(72, []))] });
const box = (device: number, top: number, bottom: number) => ({ device, top, bottom });
const LINES: LineBox[] = [
  { ...box(instrument.id, 0, 20), lanes: [] },
  {
    ...box(drive.id, 20, 100),
    lanes: [
      { chain: 71, top: 30, row: 40, bottom: 80, devices: [box(drive.id, 40, 60), box(crush.id, 60, 80)] },
      { chain: 72, top: 80, row: 90, bottom: 100, devices: [] },
    ],
  },
  { ...box(filter.id, 100, 120), lanes: [] },
  { ...box(gain.id, 120, 140), lanes: [] },
];
const over = (device: Device, y: number, on = RACKED) => {
  const drag = lift(device, on);
  return drag && hover(drag, y, LINES).to;
};

test("over a rack the place is in the chain under the pointer: its row is its end, folded or not", () => {
  expect(over(gain, 25)).toEqual({ lane: null, before: drive.id });
  expect(over(gain, 35)).toEqual({ lane: 71, before: null });
  expect(over(gain, 45)).toEqual({ lane: 71, before: drive.id });
  expect(over(gain, 55)).toEqual({ lane: 71, before: crush.id });
  expect(over(gain, 75)).toEqual({ lane: 71, before: null });
  expect(over(gain, 85)).toEqual({ lane: 72, before: null });
  expect(over(gain, 105)).toEqual({ lane: null, before: filter.id });
  expect(over(drive, 500)).toEqual({ lane: null, before: null });
});

test("a place that is refused is no place: a keyed compressor over a rack, the last device outside it", () => {
  const keyed = compressorDevice({ id: 900, key: 11 });
  const on = track({ ...RACKED, devices: [...RACKED.devices, keyed] });
  expect(over(keyed, 45, on)).toBeNull();
  expect(over(keyed, 105, on)).toEqual({ lane: null, before: filter.id });
  const last = track({ racks: [rackOf(70, chainOfRack(71, [drive.id]), chainOfRack(72, []))] });
  expect(over(drive, 500, last)).toBeNull();
  expect(over(drive, 85, last)).toEqual({ lane: 72, before: null });
});
