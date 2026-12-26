// エンベロープの欄のキーは、その欄で選んだ点だけを動かし、欄の外では、もとの意味のまま。
import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { at, CUTOFF, CUTOFF_KEY, drawn } from "../test/laneFixtures";
import type { IntentCommand } from "./action";
import { focusOf, keyPoints, type Seen } from "./keyFocus";
import { resolve } from "./keymap";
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
const points = { lane: CUTOFF_KEY, first: 1, last: 1, count: 3 };
const pressed = (key: string, more = {}, picked: typeof points | null = points) =>
  resolve(
    press(key, more),
    { area: "lane", field: null, note: null, points: picked, local: ["next", "select_all"] },
    state,
  );

function sent(...args: Parameters<typeof pressed>): (IntentCommand | null)[] {
  const effect = pressed(...args)?.effect;
  if (effect?.kind !== "actions") return [];
  return effect.actions.map((action) => {
    const intent = typeof action === "object" && "alone" in action ? action.alone : action;
    const command = typeof intent === "function" ? intent(project) : null;
    return command !== null && "type" in command ? command : null;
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
  expect(sent("Delete", {}, { ...points, first: 0, last: 2 })).toMatchObject([{ type: "envelope_clear" }]);
  expect(pressed("Backspace", { repeat: true })).toEqual({ id: "envelope_remove", effect: null });
});

test("with nothing chosen the keys send nothing, but the lane still keeps them", () => {
  expect(pressed("ArrowUp", {}, null)).toEqual({ id: "envelope_step", effect: null });
  expect(pressed("Delete", {}, null)).toEqual({ id: "envelope_remove", effect: null });
  expect(pressed("ArrowRight", { metaKey: true }, null)?.effect).toEqual({
    kind: "ui",
    op: { type: "local", op: "next" },
  });
  expect(pressed("a", { metaKey: true })?.id).toBe("envelope_all");
});

const NONE = { offered: () => [] };
const seen = (own: Partial<Seen>): Seen => ({
  tag: "div",
  type: null,
  editable: false,
  area: null,
  note: null,
  target: null,
  ...own,
});

test("the lane says which points it has chosen, only on the element with the focus", () => {
  const { "data-key-points": text = "" } = keyPoints(points);
  const lane = seen({ area: "lane" });
  expect(focusOf([seen({ points: text }), lane], false, NONE)).toMatchObject({ area: "lane", points });
  expect(focusOf([seen({}), seen({ points: text }), lane], false, NONE).points).toBeNull();
  expect(focusOf([seen({ points: "1 2 lane" })], false, NONE).points).toBeNull();
  expect(keyPoints(null)).toEqual({});
});
