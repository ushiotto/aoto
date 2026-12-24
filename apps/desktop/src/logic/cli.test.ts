import { expect, test } from "vitest";
import { fileName, requestToCli, toCli } from "./cli";

test("command becomes the equivalent CLI line", () => {
  expect(toCli({ type: "clip_launch", track: 2, scene: 3 })).toBe("aoto clip-launch 2 3");
  expect(toCli({ type: "undo" })).toBe("aoto undo");
});

test("names with spaces are quoted", () => {
  expect(toCli({ type: "track_add", name: "Sub Bass" })).toBe("aoto track-add 'Sub Bass'");
});

test("file actions become live CLI lines", () => {
  expect(requestToCli({ op: "new" })).toBe("aoto --live new");
  expect(requestToCli({ op: "save", path: null })).toBe("aoto --live save");
  expect(requestToCli({ op: "open", path: "/Users/me/song.aoto" })).toBe("aoto --live open /Users/me/song.aoto");
  expect(requestToCli({ op: "save", path: "/Users/me/my song.aoto" })).toBe(
    "aoto --live save '/Users/me/my song.aoto'",
  );
  expect(requestToCli({ op: "dispatch", command: { type: "undo" } })).toBe("aoto undo");
});

test("file name is the last part of the path", () => {
  expect(fileName("/Users/me/my song.aoto")).toBe("my song.aoto");
  expect(fileName("song.aoto")).toBe("song.aoto");
});
