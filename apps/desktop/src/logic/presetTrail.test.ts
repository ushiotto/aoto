import { expect, test } from "vitest";
import { eqDevice } from "../test/deviceFixtures";
import { project, track, view } from "../test/fixtures";
import { present } from "../test/present";
import { chainOfRack, rackOf } from "../test/rackFixtures";
import type { RackChain } from "../types";
import { loadRequest } from "./presets";
import { chainChanged, deviceNow, followed, heirsIn, NO_TRAIL, passageOf, passedOn, type Heirs } from "./presetTrail";

const NONE: Heirs = new Map();
const chain = (...ids: number[]) => track({ devices: ids.map((id) => eqDevice({ id })) });
const song = (...ids: number[]) => view({ project: project({ tracks: [chain(...ids)] }), revision: 3 });
const WHOLE = { host: 10, device: null };
const SECOND = { host: 10, device: 2 };

test("the device that took the place of the one that was replaced is followed, back and forth", () => {
  const once = passedOn(NONE, SECOND, { now: song(1, 2, 3), view: song(1, 7, 3) });
  const twice = passedOn(once, SECOND, { now: song(1, 7, 3), view: song(1, 8, 3) });
  expect([2, 7, 8, 9].map((id) => deviceNow(chain(1, id, 3), 2, twice))).toEqual([2, 7, 8, null]);
  expect(loadRequest("Warm", SECOND, song(1, 8, 3), twice)).toMatchObject({ replaces: { id: 8 } });
  // 取り消して、別のものを当てた。
  const other = passedOn(twice, SECOND, { now: song(1, 2, 3), view: song(1, 9, 3) });
  expect(deviceNow(chain(1, 9, 3), 2, other)).toBe(9);
});

test("nothing is followed when the chain changed elsewhere, stayed, or was loaded as a whole", () => {
  const now = song(1, 2, 3);
  expect(passedOn(NONE, SECOND, { now, view: song(1, 7, 4) })).toBe(NONE);
  expect(passedOn(NONE, SECOND, { now, view: song(1, 7) })).toBe(NONE);
  expect(passedOn(NONE, SECOND, { now, view: now })).toBe(NONE);
  expect(passedOn(NONE, WHOLE, { now, view: song(1, 7, 3) })).toBe(NONE);
  expect(passedOn(NONE, { host: 99, device: 2 }, { now, view: song(1, 7, 3) })).toBe(NONE);
  // 輪になっても、止まる。
  expect(
    deviceNow(
      chain(1),
      5,
      new Map([
        [5, 6],
        [6, 5],
      ]),
    ),
  ).toBeNull();
});

test("the chain that was seen has to be there, except for what the user loaded meanwhile", () => {
  const [one, two, other] = [song(1, 2, 3), song(1, 7, 3), song(1, 2, 3, 4)];
  const mine = [passageOf(SECOND, { now: one, view: two })];
  const heirs = passedOn(NONE, SECOND, { now: one, view: two });
  for (const aim of [WHOLE, SECOND]) {
    expect(chainChanged(aim, { seen: one, now: one }, [], NONE)).toBeNull();
    expect(chainChanged(aim, { seen: one, now: other }, [], NONE)).toContain("ほかで変わりました");
    expect(chainChanged(aim, { seen: one, now: two }, mine, heirs)).toBeNull();
    expect(chainChanged(aim, { seen: one, now: two }, [], heirs)).not.toBeNull();
    // 自分が当てる前に、ほかが変えていた。
    expect(chainChanged(aim, { seen: other, now: two }, mine, heirs)).not.toBeNull();
    // 当てたのは、別のチェーン。
    expect(chainChanged(aim, { seen: one, now: two }, [{ ...present(mine[0]), host: "master" }], heirs)).not.toBeNull();
  }
});

const turned = (id: number) =>
  view({
    project: project({
      tracks: [track({ devices: [1, 2, 3].map((own) => eqDevice({ id: own, bypassed: own === id })) })],
    }),
  });

const between = (id: number) => ({ seen: song(1, 2, 3), now: turned(id) });

test("a setting counts when it would be replaced: of the device, or of any device of the chain", () => {
  expect(chainChanged(SECOND, between(3), [], NONE)).toBeNull();
  expect(chainChanged(SECOND, between(2), [], NONE)).not.toBeNull();
  expect(chainChanged(WHOLE, between(3), [], NONE)).not.toBeNull();
});

const mixed = (...chains: RackChain[]) =>
  view({
    project: project({ tracks: [track({ devices: [eqDevice({ id: 1 })], racks: [rackOf(70, ...chains)] })] }),
    revision: 3,
  });

test("a whole chain is seen with its racks: how they are mixed counts, and so does a chain without devices", () => {
  const [own, empty] = [chainOfRack(71, [1]), chainOfRack(72, [])];
  const seen = mixed(own, empty);
  const others = [
    mixed(own),
    mixed(own, empty, chainOfRack(73, [])),
    mixed(own, { ...empty, muted: true }),
    mixed(own, { ...empty, name: "Dry" }),
    mixed({ ...own, gain_db: -6 }, empty),
  ];
  expect(chainChanged(WHOLE, { seen, now: mixed(own, empty) }, [], NONE)).toBeNull();
  for (const now of others) {
    expect(chainChanged(WHOLE, { seen, now }, [], NONE)).toContain("ほかで変わりました");
    // 1 つのデバイスを入れ替えても、ラックの混ぜ方は消えない。
    expect(chainChanged({ host: 10, device: 1 }, { seen, now }, [], NONE)).toBeNull();
    // 自分が当てて替わったぶんは、変わったことにしない。
    const mine = [passageOf(WHOLE, { now: seen, view: now })];
    expect(chainChanged(WHOLE, { seen, now }, mine, NONE)).toBeNull();
  }
});

test("adding to a chain of a rack replaces nothing, so what changed elsewhere does not stop it", () => {
  const into = { host: 10, device: null, into: { rack: 70, chain: 71 } };
  expect(chainChanged(into, between(3), [], NONE)).toBeNull();
  expect(chainChanged(into, { seen: song(1, 2, 3), now: song(1, 2) }, [], NONE)).toBeNull();
});

test("where a device went is known in the document where it went, and in no other", () => {
  const [now, after] = [song(1, 2, 3), song(1, 7, 3)];
  const other = "00000000000000a1.1";
  const trail = followed(NO_TRAIL, SECOND, { now, view: after });
  expect(heirsIn(trail, now.document)).toEqual(new Map([[2, 7]]));
  expect(heirsIn(trail, other).size).toBe(0);
  expect(heirsIn(trail, null).size).toBe(0);
  // 当てているあいだに、別の文書に替わった答え。
  expect(followed(trail, { host: 10, device: 7 }, { now: after, view: { ...song(1, 8, 3), document: other } })).toBe(
    trail,
  );
  // 次の文書で当てたら、前の文書のことは忘れる。
  const next = followed(trail, SECOND, {
    now: { ...now, document: other },
    view: { ...song(1, 9, 3), document: other },
  });
  expect(heirsIn(next, other)).toEqual(new Map([[2, 9]]));
  expect(heirsIn(next, now.document).size).toBe(0);
});
