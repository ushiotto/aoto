import { expect, test } from "vitest";
import { clip, project, track, view } from "../test/fixtures";
import { resolve } from "../test/defaultKeys";
import type { LocalOp } from "./localOp";

const LOCAL: LocalOp[] = ["next", "previous", "move_up", "move_down", "duplicate", "insert", "remove"];
const SONG = view({ project: project({ tracks: [track({ clips: [clip(), null] })] }) });
const HELD = { shiftKey: false, metaKey: false, altKey: false, ctrlKey: false, isComposing: false, repeat: false };
const STATE = { view: SONG, selected: { track: 10, scene: SONG.project.scenes[0]?.id ?? 0 }, lifted: null };
const at = (area: "scene" | "grid", local: LocalOp[], name: string, keys: object = {}) =>
  resolve({ ...HELD, key: name, ...keys }, { area, local, field: "button", note: null }, STATE);
const CMD = { metaKey: true };

test.each([
  ["ArrowDown", {}, "next"],
  ["ArrowUp", {}, "previous"],
  ["ArrowUp", CMD, "move_up"],
  ["ArrowDown", CMD, "move_down"],
  ["d", CMD, "duplicate"],
  ["m", { ...CMD, shiftKey: true }, "insert"],
  ["Backspace", {}, "remove"],
  ["Delete", {}, "remove"],
] as const)("%s %o in the row of a scene is for the scene", (name, keys, op) => {
  expect(at("scene", LOCAL, name, keys)?.effect).toEqual({ kind: "ui", op: { type: "local", op } });
  // 確認や打ちかけのあいだは、行が引き受けない。それでも、マス目のクリップには届かない。
  expect(at("scene", [], name, keys)?.effect).toBeNull();
});

test("the same keys in the grid are for the selected clip, also when a scene would take them", () => {
  const ids = [at("grid", LOCAL, "Delete"), at("grid", LOCAL, "d", CMD)].map((resolved) => resolved?.id);
  expect(ids).toEqual(["clip_delete", "clip_duplicate"]);
  expect(at("grid", LOCAL, "Delete")?.effect?.kind).toBe("actions");
});
