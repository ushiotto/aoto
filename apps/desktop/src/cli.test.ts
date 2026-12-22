import { expect, test } from "vitest";
import { toCli } from "./cli";

test("command becomes the equivalent CLI line", () => {
  expect(toCli({ type: "clip_launch", track: 2, scene: 3 })).toBe("aoto clip-launch 2 3");
  expect(toCli({ type: "undo" })).toBe("aoto undo");
});

test("names with spaces are quoted", () => {
  expect(toCli({ type: "track_add", name: "Sub Bass" })).toBe("aoto track-add 'Sub Bass'");
});
