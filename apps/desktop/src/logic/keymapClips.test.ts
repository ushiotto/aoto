// クリップを運ぶキーは、マス目の中だけで効き、押しっぱなしでは繰り返さず、Command を送るのは置くときだけ。
import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { resolve } from "../test/defaultKeys";
import { CLIP_KEYS } from "./keymapClips";

const state = { view: view(), selected: { track: 10, scene: 1 }, lifted: null };
const press = (key: string) => ({
  key,
  metaKey: true,
  shiftKey: false,
  altKey: false,
  ctrlKey: false,
  isComposing: false,
  repeat: false,
});
const pressed = (key: string, area: "grid" | "roll" | "global", field: "text" | null = null) =>
  resolve(press(key), { area, field, note: null, local: [] }, state)?.id ?? null;

test("the keys work in the grid, and mean the notes in the piano roll, and leave the text fields alone", () => {
  expect(["x", "c", "v", "d"].map((key) => pressed(key, "grid"))).toEqual([
    "clip_cut",
    "clip_lift",
    "clip_paste",
    "clip_duplicate",
  ]);
  expect(["x", "c", "v", "d"].map((key) => pressed(key, "roll"))).toEqual([
    "note_cut",
    "note_copy",
    "note_paste",
    "note_duplicate",
  ]);
  for (const key of ["x", "c", "v", "d"]) {
    expect(pressed(key, "global")).toBeNull();
    // 名前を打っているあいだは、どれも、うしろのクリップとノートに触らない。
    expect(pressed(key, "grid", "text")).toBeNull();
    expect(pressed(key, "roll", "text")).toBeNull();
  }
});

const withShift = (area: "grid" | "roll") =>
  resolve({ ...press("d"), shiftKey: true }, { area, field: null, note: null, local: [] }, state)?.id;

test("with Shift, D puts the clip into the song, and only in the grid", () => {
  expect([withShift("grid"), withShift("roll")]).toEqual(["clip_to_song", undefined]);
});

test("holding a key does not repeat it, and cutting or copying alone sends nothing", () => {
  expect(CLIP_KEYS.map(({ repeat }) => repeat)).toEqual([false, false, false, false, false, false, false]);
  expect(CLIP_KEYS.map(({ produces }) => produces.kind)).toEqual([
    "actions",
    "actions",
    "ui",
    "ui",
    "actions",
    "actions",
    "actions",
  ]);
});
