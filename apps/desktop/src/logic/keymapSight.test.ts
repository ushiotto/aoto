import { expect, test } from "vitest";
import { resolve } from "../test/defaultKeys";
import { view } from "../test/fixtures";
import type { Area } from "./keyPress";
import { SIGHT_KEYS, SIGHTS } from "./keymapSight";

const pressed = (key: string, area: Area) =>
  resolve(
    { key, shiftKey: false, metaKey: false, altKey: false, ctrlKey: false, isComposing: false, repeat: true },
    { area, field: null, note: null, local: ["half_back", "half_next"] },
    { view: view(), selected: null, lifted: null },
  );

const ui = (id: string, op: string) => ({ id, effect: { kind: "ui", op: { type: "local", op } } });

test("PageUp and PageDown move the sight by half in the song and its line, held down too", () => {
  for (const area of ["song", "line"] as const) {
    expect(pressed("PageUp", area)).toEqual(ui("song_half_back", "half_back"));
    expect(pressed("PageDown", area)).toEqual(ui("song_half_next", "half_next"));
  }
  expect(pressed("PageDown", "grid")).toBeNull();
});

test("nothing that moves the sight is a request", () => {
  const kinds = [...SIGHT_KEYS, ...SIGHTS].map(({ produces }) => produces.kind);
  expect(kinds.filter((kind) => kind !== "ui")).toEqual([]);
});
