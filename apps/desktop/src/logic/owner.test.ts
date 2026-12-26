import { expect, test } from "vitest";
import { clipKey, clipOwner, parseOwner, sendKey } from "./owner";

const SEND = sendKey(10, 20);

test("the name of a device or a send survives being written in an attribute", () => {
  expect(parseOwner("1007")).toBe(1007);
  expect(parseOwner(SEND)).toBe(SEND);
  for (const other of ["", "send:10", "send:10:x", "10:20", "note 1007"]) expect(parseOwner(other)).toBeNull();
});

test("a clip's name survives too, and is read back as the clip; the others are not clips", () => {
  expect(parseOwner(clipKey(51))).toBe(clipKey(51));
  expect(clipOwner(clipKey(51))).toBe(51);
  expect([clipOwner(SEND), clipOwner(1007)]).toEqual([null, null]);
});
