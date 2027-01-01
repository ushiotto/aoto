import { expect, test } from "vitest";
import type { Focus } from "./keyPress";
import { resolve } from "../test/defaultKeys";
import { TABLE_KEYS, TABLES } from "./keymapTable";
import { LOCAL_OPS } from "./localOp";

const focus: Focus = {
  area: "table",
  field: null,
  note: null,
  picked: null,
  marker: null,
  notes: null,
  local: LOCAL_OPS,
};
const pressed = (key: string, held: object = {}) => {
  const press = { key, code: "", metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, ...held };
  const seen = { view: null, selected: null, lifted: null };
  return resolve({ repeat: false, isComposing: false, keyCode: 0, ...press }, focus, seen)?.effect;
};
const FINE = { shiftKey: true };
const local = (op: string) => ({ kind: "ui", op: { type: "local", op } });

test("the arrows move the end that has the focus, finely with shift", () => {
  expect([
    pressed("ArrowRight"),
    pressed("ArrowLeft"),
    pressed("ArrowRight", FINE),
    pressed("ArrowLeft", FINE),
  ]).toEqual([local("move_next"), local("move_back"), local("fine_next"), local("fine_back")]);
});

test("the keys send nothing by themselves, and only the button cuts", () => {
  expect(new Set(TABLE_KEYS.map(({ produces }) => produces.kind))).toEqual(new Set(["ui"]));
  expect(TABLES.find(({ id }) => id === "table_cut")?.produces).toMatchObject({ kind: "request", ops: ["table_cut"] });
});
