// パッドの分からないトラックがあるあいだに、画面が言うことと、送らないもの。「無い」「空」「変わった」とは言わない。
import { expect, test } from "vitest";
import type { SentCommand } from "../logic/action";
import { arrivalAt, isStillThere } from "../logic/foundDrag";
import { padTarget } from "../logic/foundPads";
import { intoObjection, spreadObjection } from "../logic/premiseInto";
import { holdsPad, isPad } from "../logic/premisePads";
import { spotsAt } from "../logic/spread";
import { project, view } from "./fixtures";
import { drumTrack, padOn } from "./padFixture";

const KIT = drumTrack([padOn(1, 36, null), padOn(2, 38, null)]);
const SONG = project({ tracks: [KIT] });
const HALF = project({ tracks: [{ ...KIT, pads: { at: 9, list: null } }] });
const at = { id: KIT.id };
const [seen, short] = [view({ project: SONG }), view({ project: HALF })];

test("a sound over a cell that is not known is neither let go nor called too many", () => {
  const free = { track: KIT.id, note: 40, pad: null };
  const kick = { track: KIT.id, note: 36, pad: 1 };
  expect([free, kick].map((pad) => isStillThere(HALF, { over: null, pad }))).toEqual([true, true]);
  expect([free, kick].map((pad) => padTarget(HALF, pad))).toEqual([null, null]);
  expect(arrivalAt(HALF, "a.wav", { over: null, pad: free }, false).words).toContain("まだ読んでいます");
  expect(spotsAt(HALF, 2, { over: null, pad: free })).toContain("まだ読んでいます");
  expect(spotsAt(SONG, 2, { over: null, pad: free })).toMatchObject({ notes: [40, 41] });
});

test("an import into pads that are not known is stopped for that reason", () => {
  const places = [
    { type: "pad", track: at, pad: { id: 1 } },
    { type: "new_pad", track: at, note: 40 },
  ] as const;
  expect(places.map((into) => intoObjection(into, seen, seen))).toEqual([null, null]);
  for (const into of places) expect(intoObjection(into, seen, short)).toContain("まだ読んでいます");
  const spread = { type: "pads", track: at, note: 40 } as const;
  expect(spreadObjection(spread, 2, seen, seen)).toBeNull();
  expect(spreadObjection(spread, 2, seen, short)).toContain("まだ読んでいます");
});

test("no pad is added, changed or cleared on what is not known, also when it was not known before", () => {
  const all: SentCommand[] = [
    { type: "pad_add", track: at, note: 40 },
    { type: "pads_clear", track: at },
    { type: "pad_remove", track: at, pad: { id: 1 } },
    { type: "pad_rename", track: at, pad: { id: 1 }, name: "Kick" },
  ];
  const holds = (before: typeof SONG, now: typeof SONG) =>
    all.filter((own) => isPad(own)).map((own) => holdsPad(own, { seen: before, now }));
  expect(holds(SONG, SONG)).toEqual([true, true, true, true]);
  expect(holds(HALF, HALF)).toEqual([false, false, false, false]);
  expect(holds(SONG, HALF)).toEqual([false, false, false, false]);
  expect(holds(HALF, SONG).slice(0, 3)).toEqual([false, false, false]);
});
