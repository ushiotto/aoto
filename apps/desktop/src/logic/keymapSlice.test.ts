import { expect, test } from "vitest";
import type { Focus } from "./keyPress";
import { resolve } from "../test/defaultKeys";
import { SLICE_KEYS } from "./keymapSlice";
import { LOCAL_OPS } from "./localOp";

const focus: Focus = {
  area: "slice",
  field: null,
  note: null,
  picked: null,
  marker: null,
  notes: null,
  local: LOCAL_OPS,
};
const pressed = (key: string, held: object = {}) => {
  const press = { key, code: "", metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, ...held };
  const found = resolve({ repeat: false, isComposing: false, keyCode: 0, ...press }, focus, {
    view: null,
    selected: null,
    lifted: null,
  });
  return found?.effect;
};
const local = (op: string) => ({ kind: "ui", op: { type: "local", op } });

test("the arrows move the chosen line by three sizes of step, and choose with ⌘", () => {
  expect([
    pressed("ArrowRight"),
    pressed("ArrowLeft", { shiftKey: true }),
    pressed("ArrowRight", { altKey: true }),
    pressed("ArrowLeft", { metaKey: true }),
  ]).toEqual([local("move_next"), local("fine_back"), local("hop_next"), local("previous")]);
});

test("Enter hears the slice and Delete removes the line", () => {
  expect([pressed("Enter"), pressed("Delete")]).toEqual([local("commit"), local("remove")]);
});

test("the keys send nothing by themselves", () => {
  expect(new Set(SLICE_KEYS.map(({ produces }) => produces.kind))).toEqual(new Set(["ui"]));
});
