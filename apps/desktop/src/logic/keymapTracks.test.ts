import { expect, test } from "vitest";
import { clip, project, track, view } from "../test/fixtures";
import { resolve } from "../test/defaultKeys";
import type { LocalOp } from "./localOp";

const LOCAL: LocalOp[] = ["next", "previous", "move_back", "move_next", "duplicate", "remove"];
const SONG = view({ project: project({ tracks: [track({ clips: [clip(), null] })] }) });
const HELD = { shiftKey: false, metaKey: false, altKey: false, ctrlKey: false, isComposing: false, repeat: false };
const STATE = { view: SONG, selected: { track: 10, scene: SONG.project.scenes[0]?.id ?? 0 }, lifted: null };
const at = (area: "track" | "grid", local: LocalOp[], name: string, keys: object = {}) =>
  resolve({ ...HELD, key: name, ...keys }, { area, local, field: "button", note: null }, STATE);
const CMD = { metaKey: true };

test.each([
  ["ArrowRight", {}, "next"],
  ["ArrowLeft", {}, "previous"],
  ["ArrowLeft", CMD, "move_back"],
  ["ArrowRight", CMD, "move_next"],
  ["d", CMD, "duplicate"],
  ["Backspace", {}, "remove"],
  ["Delete", {}, "remove"],
] as const)("%s %o in the head of a track is for the track", (name, keys, op) => {
  expect(at("track", LOCAL, name, keys)?.effect).toEqual({ kind: "ui", op: { type: "local", op } });
  // 確認や打ちかけのあいだは、見出しが引き受けない。それでも、マス目のクリップには届かない。
  expect(at("track", [], name, keys)?.effect).toBeNull();
});

test("the same keys in the grid are for the selected clip, also when a track would take them", () => {
  const ids = [at("grid", LOCAL, "Delete"), at("grid", LOCAL, "d", CMD)].map((resolved) => resolved?.id);
  expect(ids).toEqual(["clip_delete", "clip_duplicate"]);
});
