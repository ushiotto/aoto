import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { resolve } from "../test/defaultKeys";
import type { Area } from "./keyPress";
import { LOCAL_OPS } from "./localOp";

const HELD = { shiftKey: false, metaKey: false, altKey: false, ctrlKey: false, isComposing: false, repeat: false };
const pressed = (key: string, held: Partial<typeof HELD>, area: Area = "song") => {
  const found = resolve(
    { ...HELD, key, ...held },
    { area, field: null, note: null, local: [...LOCAL_OPS] },
    { view: view(), selected: null, lifted: null },
  );
  return found?.effect?.kind === "ui" && found.effect.op.type === "local" ? found.effect.op.op : null;
};
const ARROWS = ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"];

test("the keys of a chosen placement, in the song only", () => {
  expect([pressed("d", { metaKey: true }), pressed("e", { metaKey: true }), pressed("Delete", {})]).toEqual([
    "duplicate",
    "split",
    "remove",
  ]);
  expect([pressed("d", { metaKey: true }, "roll"), pressed("e", { metaKey: true }, "roll")]).toEqual([null, null]);
});

test("Option and Command step the end of the fade in, with Shift the start of the fade out", () => {
  const keys = ARROWS.slice(0, 2);
  const held = { altKey: true, metaKey: true, repeat: true };
  expect(keys.map((key) => pressed(key, held))).toEqual(["fade_in_back", "fade_in_next"]);
  expect(keys.map((key) => pressed(key, { ...held, shiftKey: true }))).toEqual(["fade_out_back", "fade_out_next"]);
  expect(keys.map((key) => pressed(key, held, "roll"))).toEqual([null, null]);
});

test("Option steps, with Shift the end; Shift and Command the start; Command-D and E do not repeat", () => {
  expect(ARROWS.map((key) => pressed(key, { altKey: true }))).toEqual([
    "move_back",
    "move_next",
    "move_up",
    "move_down",
  ]);
  expect(ARROWS.map((key) => pressed(key, { altKey: true, shiftKey: true }))).toEqual([
    "end_back",
    "end_next",
    null,
    null,
  ]);
  expect(ARROWS.map((key) => pressed(key, { metaKey: true, shiftKey: true }))).toEqual([
    "start_back",
    "start_next",
    null,
    null,
  ]);
  const repeat = true;
  expect([pressed("d", { metaKey: true, repeat }), pressed("ArrowLeft", { altKey: true, repeat })]).toEqual([
    null,
    "move_back",
  ]);
});
