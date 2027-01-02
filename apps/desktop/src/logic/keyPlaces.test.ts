import { expect, test } from "vitest";
import { OPERATIONS } from "./keymap";
import { PLACES } from "./keyPlaces";
import { REFUSED } from "./keyRefused";

const rowOf = (id: string) => OPERATIONS.find((row) => row.id === id);

test("60 operations without a key say where one would work, and none of them has one", () => {
  const ids = Object.keys(PLACES);
  expect(ids).toHaveLength(60);
  for (const id of ids) {
    expect(rowOf(id), id).toMatchObject({ unkeyed: true, chords: [] });
    expect(rowOf(id)?.areas, id).not.toEqual([]);
  }
});

test("a key presses the button of 38, and the other 22 build what they send", () => {
  const isPressed = Object.keys(PLACES).filter((id) => rowOf(id)?.press !== undefined);
  expect(isPressed).toHaveLength(38);
  const built = Object.keys(PLACES).filter((id) => rowOf(id)?.press === undefined);
  expect(new Set(built.map((id) => rowOf(id)?.produces.kind))).toEqual(new Set(["actions"]));
});

test("an operation is refused once, for one reason, and then works nowhere", () => {
  const ids = REFUSED.flatMap(({ operations }): readonly string[] => operations);
  expect(new Set(ids).size).toBe(ids.length);
  expect(ids.filter((id) => rowOf(id)?.areas.length !== 0)).toEqual([]);
  expect(ids.filter((id) => Object.hasOwn(PLACES, id))).toEqual([]);
});
