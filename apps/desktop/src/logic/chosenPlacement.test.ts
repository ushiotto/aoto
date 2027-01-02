// 曲の配置を選んだとき: 開くのはその配置のクリップで、マス目のキーは効かず、動いても同じものを指す。
import { expect, test } from "vitest";
import { clip, note, project, track, view } from "../test/fixtures";
import { placement } from "../test/songRoll";
import type { Clip, PlacementSummary, Project } from "../types";
import { createSelected, deleteClip, duplicateSelected, liftSelected, pasteLifted } from "./keyActions";
import type { Context } from "./keyPress";
import { NOTHING_PICKED, pick, pickedIn } from "./picked";
import { checkedRequest } from "./premise";
import { lacks } from "./clipContent";
import { openClip, openContent, opensBelow, sameChosen, type Placed } from "./slots";

const HERE: Placed = { track: 10, clip: 60 };
const RIFF = { track: 10, scene: 1 };
/** 1 つのスロットのクリップと、曲の並びを持つトラック。`open` は、中身の届いているクリップ。 */
const songOf = (placements: PlacementSummary[], open?: Clip): Project => {
  const { song: _, ...plain } = track({ clips: [clip({ id: 50, name: "Riff" }), null] });
  const made = project({ tracks: [{ ...plain, song: { at: 1, list: placements } }] }, null);
  return open === undefined ? made : { ...made, open };
};
const SONG = songOf([placement(60, 0, 8), placement(61, 8, 16)]);
const context = (selected: Placed | null, song = SONG): Context => ({
  state: { view: view({ project: song }), selected, lifted: { way: "copy", clip: 50, from: RIFF } },
  focus: { area: "grid", field: null, note: null, local: [] },
  key: "Delete",
});

test("a chosen placement opens its own clip, and its content once that is here", () => {
  expect(openClip(SONG, HERE)?.clip.id).toBe(60);
  expect(openContent(SONG, HERE)).toBeNull();
  expect(lacks(view({ project: SONG }), 60)).toBe(true);
  const whole = clip({ id: 60, notes: [note({ id: 9 })] });
  expect(openContent(songOf([placement(60, 0, 8)], whole), HERE)?.clip).toBe(whole);
  expect(opensBelow(SONG, HERE)).toBe(true);
});

test("the keys of the grid leave a placement alone", () => {
  const there = context(HERE);
  expect([deleteClip(there), createSelected(there), duplicateSelected(there), pasteLifted(there)]).toEqual([
    [],
    [],
    [],
    [],
  ]);
  expect(liftSelected("move")(there)).toBeNull();
});

test("a placement stays chosen while it moves and is split, and opens nothing once it is gone", () => {
  const picked = pick(NOTHING_PICKED, { kind: "selected", at: HERE });
  // 分けると、左がもとの ID を持ち続ける。
  const split = songOf([placement(60, 4, 6), placement(62, 6, 12)]);
  const after = pickedIn(picked, split, SONG);
  expect(after.selected).toEqual(HERE);
  expect(openClip(split, after.selected)?.clip.id).toBe(60);
  expect(openClip(songOf([placement(61, 8, 16)]), after.selected)).toBeNull();
  expect(opensBelow(songOf([]), after.selected)).toBe(false);
});

test("a slot and a placement are never the same choice, and the panel on the right follows both", () => {
  expect([sameChosen(HERE, { ...HERE }), sameChosen(HERE, { track: 10, clip: 61 })]).toEqual([true, false]);
  expect([sameChosen(HERE, { track: 10, scene: 60 }), sameChosen({ track: 10, scene: 60 }, HERE)]).toEqual([
    false,
    false,
  ]);
  expect([sameChosen(HERE, null), sameChosen(null, null)]).toEqual([false, true]);
  const right = { ...NOTHING_PICKED, chain: 11 };
  expect(pick(right, { kind: "selected", at: HERE }).chain).toBe(10);
  const none = pick(pick(right, { kind: "selected", at: HERE }), { kind: "selected", at: null });
  expect([none.selected, none.chain]).toEqual([null, 10]);
});

/** 配置 60 にノートを足す依頼。送る直前の中身は `now`。 */
const add = (now: Project) =>
  checkedRequest(
    [
      {
        type: "note_add",
        track: { id: 10 },
        scene: { clip: 60 },
        pitch: 60,
        start: 0,
        length: 1,
        velocity: 1,
      },
    ],
    view({ project: SONG }),
    view({ project: now, revision: 7 }),
    "g",
  );

test("a note for a placement is sent while the placement is there, and not after", () => {
  expect(add(songOf([placement(60, 4, 12)]))).not.toBeNull();
  expect(add(songOf([placement(61, 8, 16)]))).toBeNull();
});
