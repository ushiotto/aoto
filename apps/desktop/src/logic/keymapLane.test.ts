// エンベロープの欄のキーは、その欄で選んだ点だけを動かし、欄の外では、もとの意味のまま。
import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { at, CUTOFF, drawn, laneFor } from "../test/laneFixtures";
import { commandsOf, type SentCommand } from "./action";
import { focusOf, type Seen } from "./keyFocus";
import { resolve } from "../test/defaultKeys";
import { choose, pickedBy } from "./laneChoice";
import type { PickedPoints } from "./lanePicked";
import { scaleOf } from "./laneScale";

const project = drawn([{ target: CUTOFF, points: [at(0, 200), at(1, 800), at(2, 400)] }]);
const state = { view: view({ project }), selected: { track: 10, scene: 1 }, lifted: null };
const press = (key: string, more: { shiftKey?: boolean; metaKey?: boolean; repeat?: boolean } = {}) => ({
  key,
  metaKey: false,
  shiftKey: false,
  altKey: false,
  ctrlKey: false,
  isComposing: false,
  repeat: false,
  ...more,
});
const lane = laneFor(CUTOFF, [at(0, 200), at(1, 800), at(2, 400)]);
const pick = (first: number, last: number) => pickedBy(choose(lane, last, { anchor: first, from: null }), lane);
const second = pick(1, 1);
const pressed = (key: string, more = {}, picked: PickedPoints | null = second) =>
  resolve(press(key, more), { area: "lane", field: null, note: null, picked, local: ["next", "select_all"] }, state);

function sent(...args: Parameters<typeof pressed>): (SentCommand | null)[] {
  const effect = pressed(...args)?.effect;
  if (effect?.kind !== "actions") return [];
  return effect.actions.map((action) => {
    const [command] = commandsOf(action, project);
    return command ?? null;
  });
}

const nudged = (direction: 1 | -1) => scaleOf(CUTOFF).nudged(800, direction, false);

test("arrows move the chosen point: along the grid, or finely", () => {
  expect(sent("ArrowRight")).toMatchObject([{ type: "envelope_move_point", point: 2, beat: 1.25, value: 800 }]);
  expect(sent("ArrowLeft", { shiftKey: true })).toMatchObject([{ beat: 0.99 }]);
  expect(sent("ArrowUp").concat(sent("ArrowDown"))).toMatchObject([
    { point: 2, beat: 1, value: nudged(1) },
    { point: 2, beat: 1, value: nudged(-1) },
  ]);
});

test("delete takes the point as one step of its own, and never by holding the key", () => {
  expect(sent("Backspace")).toMatchObject([{ type: "envelope_remove_point", point: 2 }]);
  expect(sent("Delete", {}, pick(0, 2))).toMatchObject([{ type: "envelope_clear" }]);
  expect(pressed("Backspace", { repeat: true })).toEqual({ id: "envelope_remove", effect: null });
});

test("with nothing chosen the keys send nothing, but the lane still keeps them", () => {
  expect(pressed("ArrowUp", {}, null)).toEqual({ id: "envelope_step_up", effect: null });
  expect(pressed("Delete", {}, null)).toEqual({ id: "envelope_remove", effect: null });
  expect(pressed("ArrowRight", { metaKey: true }, null)?.effect).toEqual({
    kind: "ui",
    op: { type: "local", op: "next" },
  });
  expect(pressed("a", { metaKey: true })?.id).toBe("envelope_all");
});

const seen = (own: Partial<Seen>): Seen => ({
  tag: "div",
  type: null,
  editable: false,
  area: null,
  note: null,
  target: null,
  ...own,
});

const PICKS = new Map<string | null, PickedPoints | null>([["plot", second]]);
const targets = {
  offered: () => [],
  pickedIn: (id: string | null) => PICKS.get(id) ?? null,
  markerIn: () => null,
  notesIn: () => ({ notes: null }),
  lfoIn: () => null,
};

test("the points of a lane belong to the keys only while the lane itself has the focus", () => {
  const own = seen({ target: "plot" });
  const area = seen({ area: "lane" });
  expect(focusOf([own, area], false, targets)).toMatchObject({ area: "lane", picked: second });
  expect(focusOf([seen({}), own, area], false, targets).picked).toBeNull();
});
