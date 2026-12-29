// 画面が送る移動は、モデルが受け付けるものと、過不足なく同じか。
import { expect, test } from "vitest";
import { RACK_PLACES } from "../../visual/scripts/rack_places";
import { commandOf, project, track } from "../test/fixtures";
import type { Device, Project, Rack, RackChain } from "../types";
import type { Action } from "./action";
import { drop, hover, lift, type LaneBox, type LineBox } from "./chainDrag";
import { shiftDevice } from "./devices";
import type { ChainHost } from "./host";
import { crossDevice, shiftRack } from "./rackMoves";
import { linesOf } from "./racks";

/** 送る Command の行き先: 書いていなければ `own`、外なら `none`、チェーンならその ID。何も送らないなら undefined。 */
function sentTo(action: Action | null, song: Project): { into: string; place: number } | undefined {
  const command = action && commandOf(action, song);
  if (command?.type !== "device_move") return undefined;
  const { chain = "own", position } = command;
  if (typeof chain === "string") return { into: chain, place: position };
  return { into: typeof chain.chain === "number" ? "a number" : String(chain.chain.id), place: position };
}
const ownPlace = (action: Action | null, song: Project) => {
  const to = sentTo(action, song);
  return to?.into === "own" ? to.place : undefined;
};

/** 20 px ずつの行に並べる。どのチェーンも開いてある。 */
function layOut(host: ChainHost): { lines: LineBox[]; height: number } {
  let y = 0;
  const next = () => ({ top: y, bottom: (y += 20) });
  const lane = ({ id, devices }: RackChain): LaneBox => {
    const { top, bottom: row } = next();
    const inside = devices.map((device) => Object.assign(next(), { device }));
    return { chain: id, top, row, bottom: y, devices: inside };
  };
  const lines = linesOf(host).map((line): LineBox => {
    if (line.rack === null) return Object.assign(next(), { device: line.device.id, lanes: [] });
    const { top } = next();
    const lanes = line.rack.chains.map((chain) => lane(chain));
    return { device: line.lead, top, bottom: y, lanes };
  });
  return { lines, height: y };
}

/** `device` を掴み、どの高さで離しても届く位置の、すべて。行き先ごとに。 */
function reachable(device: Device, host: ChainHost, song: Project) {
  const { lines, height } = layOut(host);
  const drag = lift(device, host);
  const heights = Array.from({ length: height / 5 + 5 }, (_, step) => step * 5 - 10);
  const places = new Map<string, Set<number>>();
  for (const y of heights) {
    const to = sentTo(drag && drop(hover(drag, y, lines)), song);
    if (to !== undefined) places.set(to.into, (places.get(to.into) ?? new Set()).add(to.place));
  }
  return Object.fromEntries([...places].map(([into, all]) => [into, [...all].toSorted((a, b) => a - b)]));
}

const songWith = (devices: Device[], racks: Rack[]) => {
  const host = { ...track(), devices, racks };
  return { host, song: project({ tracks: [host, track({ id: 2, name: "B" })] }) };
};

/** モデルが受け付ける位置を、{@link reachable} と同じ形にしたもの。 */
const acceptedBy = ({ accepted, across }: (typeof RACK_PLACES)[number]) =>
  accepted.map((own, at) => {
    const elsewhere = (across[at] ?? []).map(({ chain, places }) => [String(chain ?? "none"), places] as const);
    return Object.fromEntries([["own", own] as const, ...elsewhere].filter(([, places]) => places.length > 0));
  });

test("a drag reaches every place the model accepts, in each chain and outside, and no other", () => {
  expect(RACK_PLACES.length).toBeGreaterThan(5);
  for (const row of RACK_PLACES) {
    const { host, song } = songWith(row.devices, row.racks);
    expect(
      row.devices.map((device) => reachable(device, host, song)),
      JSON.stringify(row.racks),
    ).toEqual(acceptedBy(row));
  }
});

test("an arrow goes to the nearest place in the own chain", () => {
  for (const { devices, racks, accepted } of RACK_PLACES) {
    const { song } = songWith(devices, racks);
    expect(
      devices.map(({ id }) => [ownPlace(shiftDevice(id, -1), song), ownPlace(shiftDevice(id, 1), song)]),
      JSON.stringify(racks),
    ).toEqual(
      accepted.map((places, at) => [
        places.findLast((place) => place < at + 1),
        places.find((place) => place > at + 1),
      ]),
    );
  }
});

/** ラックをまるごと動かす Command の位置。何も送らないなら undefined。 */
function rackPlace(action: Action | null, song: Project, rack: Rack): number | undefined {
  const command = action && commandOf(action, song);
  if (command === null) return undefined;
  expect(command).toMatchObject({ type: "rack_move", track: { id: 10 }, rack: { id: rack.id } });
  return command.type === "rack_move" ? command.position : undefined;
}

/** `rack` を掴み、どの高さで離しても届く位置の、すべて。 */
function rackReach(rack: Rack, host: ChainHost, song: Project): number[] {
  const { lines, height } = layOut(host);
  const drag = lift(rack, host);
  const places = Array.from({ length: height / 5 + 5 }, (_, step) =>
    rackPlace(drag && drop(hover(drag, step * 5 - 10, lines)), song, rack),
  );
  return [...new Set(places.filter((place) => place !== undefined))].toSorted((a, b) => a - b);
}

test("a rack is dragged to every place the model accepts, and to no other", () => {
  expect(RACK_PLACES.flatMap(({ moves }) => moves.flat()).length).toBeGreaterThan(30);
  for (const { devices, racks, moves } of RACK_PLACES) {
    const { host, song } = songWith(devices, racks);
    expect(
      racks.map((rack) => rackReach(rack, host, song)),
      JSON.stringify(racks),
    ).toEqual(moves);
  }
});

/** ラックごとの、前とうしろの、いちばん近い位置。 */
function nearest({ devices, racks, moves }: (typeof RACK_PLACES)[number]) {
  return moves.map((places, at) => {
    const members = racks[at]?.chains.flatMap((chain) => chain.devices) ?? [];
    const now = devices.findIndex(({ id }) => members.includes(id)) + 1;
    return [places.findLast((place) => place < now), places.find((place) => place > now)];
  });
}

test("an arrow takes a rack to the nearest place on either side", () => {
  for (const row of RACK_PLACES) {
    const { song } = songWith(row.devices, row.racks);
    expect(
      row.racks.map((rack) => ([-1, 1] as const).map((way) => rackPlace(shiftRack(rack.id, way), song, rack))),
      JSON.stringify(row.racks),
    ).toEqual(nearest(row));
  }
});

/** 境を越える矢印が送るもののうち、モデルが受け付けるものと、受け付けないもの。 */
function crossings(row: (typeof RACK_PLACES)[number]) {
  const { song } = songWith(row.devices, row.racks);
  const sent = row.devices.flatMap(({ id }, at) =>
    ([-1, 1] as const).flatMap((direction) => {
      const to = sentTo(crossDevice(id, direction), song);
      return to === undefined ? [] : [{ at, to }];
    }),
  );
  const takes = ({ at, to }: (typeof sent)[number]) =>
    row.across[at]?.some(({ chain, places }) => String(chain ?? "none") === to.into && places.includes(to.place)) ===
    true;
  return { taken: sent.filter((one) => takes(one)), refused: sent.filter((one) => !takes(one)) };
}

test("shift and an arrow cross a border only to a place the model accepts, never within the chain", () => {
  const all = RACK_PLACES.map((row) => crossings(row));
  expect(all.flatMap(({ refused }) => refused)).toEqual([]);
  expect(all.flatMap(({ taken }) => taken).length).toBeGreaterThan(40);
});
