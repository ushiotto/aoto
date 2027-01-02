// パッドの分からないトラックがあるあいだの、つまみの値と、キットについての言葉。
import { expect, test } from "vitest";
import { holding, stillOn } from "../logic/held";
import { isThere } from "../logic/knobs";
import { padKey } from "../logic/owner";
import { chainHears } from "../logic/padExits";
import { padsKept } from "../logic/presetPads";
import { project } from "./fixtures";
import { drumTrack, padOn } from "./padFixture";
import { chainOfRack, rackOf } from "./rackFixtures";

const KIT = drumTrack([padOn(1, 36, null), padOn(2, 38, null)]);
const UNREAD = { ...KIT, pads: { at: 9, list: null } };
const SONG = project({ tracks: [KIT] });
const HALF = project({ tracks: [UNREAD] });

test("a value of a pad is kept until it is known that the pad is gone", () => {
  const held = holding(SONG, padKey(1));
  expect([isThere(HALF, held.owner), stillOn(held, ["pad_pan"], HALF)]).toEqual([true, true]);
  const none = project({ tracks: [drumTrack([])] });
  expect(isThere(none, held.owner)).toBe(false);
});

test("a preset is told to take the pads along, and a chain does not count them, while they are not known", () => {
  const aim = { host: KIT.id, device: null };
  expect(padsKept(KIT, aim)).toContain("パッド 2 枚と、その音も入ります");
  expect(padsKept(UNREAD, aim)).toContain("パッドと、その音も入ります");
  expect(padsKept(drumTrack([]), aim)).toBeNull();
  const rack = rackOf(50, chainOfRack(51, []), chainOfRack(52, []));
  expect(chainHears({ ...UNREAD, racks: [rack] }, rack, 51)).toBeNull();
});
