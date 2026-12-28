// 画面が行き先のチェーンを書かずに送る移動は、モデルが受け付けるものと同じか。
import { expect, test } from "vitest";
import { RACK_PLACES } from "../../visual/scripts/rack_places";
import { commandOf, project, track } from "../test/fixtures";
import type { Device, Project, Rack } from "../types";
import type { Action } from "./action";
import { drop, hover, lift } from "./chainDrag";
import { shiftDevice } from "./devices";
import type { ChainHost } from "./host";
import { homeOf, leadOf, linesOf } from "./racks";

/** 送る Command が動かす先の位置。何も送らないなら undefined。 */
function placeSent(action: Action | null, song: Project): number | undefined {
  const command = action && commandOf(action, song);
  return command?.type === "device_move" ? command.position : undefined;
}

/** `device` を掴み、どの高さで離しても届く位置の、すべて。 */
function reachable(device: Device, host: ChainHost, song: Project): number[] {
  const drag = lift(device, host);
  if (drag === null) return [];
  const rows = homeOf(host, device.id)?.chain.devices ?? linesOf(host).map((line) => leadOf(line));
  const boxes = rows.map((id, row) => ({ device: id, top: row * 20, bottom: row * 20 + 20 }));
  const heights = Array.from({ length: rows.length * 4 + 1 }, (_, step) => step * 5);
  const places = heights.map((y) => placeSent(drop(hover(drag, y, boxes)), song));
  return [...new Set(places.filter((place) => place !== undefined))].toSorted((a, b) => a - b);
}

/** 行き先のチェーンを書かないで動かせる位置を、画面のドラッグと矢印について、デバイスごとに。 */
const movesOf = (devices: Device[], racks: Rack[]) => {
  const host = { ...track(), devices, racks };
  const song = project({ tracks: [host] });
  return devices.map((device) => ({
    dragged: reachable(device, host, song),
    up: placeSent(shiftDevice(device.id, -1), song),
    down: placeSent(shiftDevice(device.id, 1), song),
  }));
};

test("the window moves a device without naming a chain exactly where the model accepts it", () => {
  expect(RACK_PLACES.length).toBeGreaterThan(5);
  for (const { devices, racks, accepted } of RACK_PLACES)
    expect(movesOf(devices, racks), JSON.stringify(racks)).toEqual(
      accepted.map((places, at) => ({
        dragged: places,
        // 矢印は、許される位置のうち、いちばん近いものへ。
        up: places.findLast((place) => place < at + 1),
        down: places.find((place) => place > at + 1),
      })),
    );
});
