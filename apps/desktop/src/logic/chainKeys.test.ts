import { expect, test } from "vitest";
import { eqDevice } from "../test/deviceFixtures";
import { chainOfRack, rackOf } from "../test/rackFixtures";
import { fullChain, project, track, view } from "../test/fixtures";
import type { Project } from "../types";
import { commandsOf } from "./action";
import { crossBorder, nudgeDevice, nudgeParam, resetFocused } from "./chainKeys";
import type { Context, Focus } from "./keyPress";
import { chainKey, rackKey, type Owner } from "./owner";

const { gain, crush } = fullChain();
const eq = eqDevice({ eq_bell1_hz: 1000, eq_bell1_db: 3 });
const song: Project = project({ tracks: [track({ devices: [...track().devices, eq] })] });

const at = (key: string, focus: Partial<Focus>): Context => ({
  state: { view: view({ project: song }), selected: null, lifted: null },
  focus: { area: "chain", field: null, note: null, local: [], ...focus },
  key,
});
const sent = (actions: ReturnType<typeof nudgeDevice>) => actions.flatMap((action) => commandsOf(action, song));

test("an arrow moves the focused dial: right and up are more", () => {
  const focus: Partial<Focus> = { owner: gain.id, params: ["gain_db"] };
  for (const [key, value] of [
    ["ArrowRight", 1],
    ["ArrowUp", 1],
    ["ArrowLeft", -1],
    ["ArrowDown", -1],
  ] as const) {
    expect(sent(nudgeParam(false)(at(key, focus)))).toMatchObject([{ param: "gain_db", value }]);
  }
  expect(sent(nudgeParam(true)(at("ArrowUp", focus)))).toMatchObject([{ value: 0.1 }]);
});

test("on an EQ handle left and right are the frequency, up and down the gain", () => {
  const focus: Partial<Focus> = { owner: eq.id, params: ["eq_bell1_hz", "eq_bell1_db"] };
  expect(sent(nudgeParam(false)(at("ArrowRight", focus)))).toMatchObject([{ param: "eq_bell1_hz", value: 1120 }]);
  expect(sent(nudgeParam(false)(at("ArrowDown", focus)))).toMatchObject([{ param: "eq_bell1_db", value: 2 }]);
});

test("delete puts every value of the focused dial back to its default, as one operation", () => {
  expect(resetFocused(at("Delete", { owner: eq.id, params: ["eq_bell1_hz", "eq_bell1_db"] }))).toHaveLength(1);
  expect(sent(resetFocused(at("Delete", { owner: eq.id, params: ["eq_bell1_hz", "eq_bell1_db"] })))).toMatchObject([
    { param: "eq_bell1_hz", value: 500 },
    { param: "eq_bell1_db", value: 0 },
  ]);
  expect(sent(resetFocused(at("Delete", { owner: 999, params: ["gain_db"] })))).toEqual([]);
});

test("command and an arrow move the focused device by one place", () => {
  expect(sent(nudgeDevice(at("ArrowUp", { owner: crush.id })))).toMatchObject([{ type: "device_move", position: 2 }]);
  expect(sent(nudgeDevice(at("ArrowDown", { owner: crush.id })))).toMatchObject([{ position: 4 }]);
});

// 行き先を書かずに送れば、アプリが、いまのチェーンの外への移動を断る
// (crates/aoto-core/tests/rack_places.rs の a_move_that_names_no_chain_never_crosses_the_edge_of_a_rack)。
test("the arrows never say which chain a device goes to, so it cannot cross the edge of a rack", () => {
  for (const key of ["ArrowUp", "ArrowDown"]) {
    const [command, ...more] = sent(nudgeDevice(at(key, { owner: crush.id })));
    expect(more).toEqual([]);
    expect(command).toMatchObject({ type: "device_move" });
    expect(command).not.toHaveProperty("chain");
  }
});

test("shift, command and an arrow take the focused device into the chain of a rack", () => {
  const racked = project({
    tracks: [
      track({
        devices: [...track().devices, eq],
        racks: [rackOf(70, chainOfRack(71, [crush.id]), chainOfRack(72, [eq.id]))],
      }),
    ],
  });
  const crossed = (key: string, owner: number) =>
    crossBorder(at(key, { owner })).flatMap((action) => commandsOf(action, racked));
  expect(crossed("ArrowUp", gain.id)).toMatchObject([{ type: "device_move", chain: { chain: { id: 72 } } }]);
  expect(crossed("ArrowUp", crush.id)).toMatchObject([{ type: "device_move", chain: "none" }]);
});

test("command and an arrow move the rack whose head is focused; its dials and chains do not", () => {
  const racked = project({ tracks: [track({ racks: [rackOf(70, chainOfRack(71, [crush.id]))] })] });
  const moved = (key: string, owner: Owner) =>
    nudgeDevice(at(key, { owner })).flatMap((action) => commandsOf(action, racked));
  expect(moved("ArrowUp", rackKey(70))).toEqual([
    { type: "rack_move", track: { id: 10 }, rack: { id: 70 }, position: 2 },
  ]);
  expect(moved("ArrowDown", rackKey(70))).toMatchObject([{ type: "rack_move", position: 4 }]);
  expect(moved("ArrowUp", rackKey(99))).toEqual([]);
  expect(moved("ArrowUp", chainKey(71))).toEqual([]);
  expect(crossBorder(at("ArrowUp", { owner: rackKey(70) }))).toEqual([]);
});

test("without a focused dial or device nothing is sent", () => {
  expect(crossBorder(at("ArrowUp", {}))).toEqual([]);
  expect(nudgeParam(false)(at("ArrowUp", { owner: gain.id }))).toEqual([]);
  expect(nudgeParam(false)(at("ArrowUp", { params: ["gain_db"] }))).toEqual([]);
  expect(resetFocused(at("Delete", {}))).toEqual([]);
  expect(nudgeDevice(at("ArrowUp", {}))).toEqual([]);
});
