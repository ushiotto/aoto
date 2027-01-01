import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { resolve } from "../test/defaultKeys";
import type { Area } from "./keyPress";
import { registryProblems } from "./keyGuard";
import { PLACE_KEYS } from "./keymapPlace";
import { SONG_KEYS, SONGS } from "./keymapSong";

const pressed = (key: string, area: Area, metaKey = false) =>
  resolve(
    { key, shiftKey: false, metaKey, altKey: false, ctrlKey: false, isComposing: false, repeat: false },
    { area, field: null, note: null, local: ["zoom_in", "zoom_out", "zoom_whole"] },
    { view: view(), selected: null, lifted: null },
  );
const ui = (id: string, op: object) => ({ id, effect: { kind: "ui", op } });

test("Command-1 and Command-2 open the two pages from anywhere", () => {
  expect(pressed("1", "chain", true)).toEqual(ui("page_session", { type: "page", song: false }));
  expect(pressed("2", "grid", true)).toEqual(ui("page_song", { type: "page", song: true }));
  expect(pressed("2", "dialog", true)).toBeNull();
});

test("+, - and 0 zoom the song only while the focus is in it", () => {
  expect(["=", "-", "0"].map((key) => pressed(key, "song"))).toEqual([
    ui("song_zoom_in", { type: "local", op: "zoom_in" }),
    ui("song_zoom_out", { type: "local", op: "zoom_out" }),
    ui("song_whole", { type: "local", op: "zoom_whole" }),
  ]);
  expect(["=", "-", "0"].map((key) => pressed(key, "grid"))).toEqual([null, null, null]);
  // 線の欄の中では効き、クリップのエンベロープの欄では、効くとも言わない。
  expect(["=", "-", "0"].map((key) => pressed(key, "line")?.id)).toEqual([
    "song_zoom_in",
    "song_zoom_out",
    "song_whole",
  ]);
  expect(["=", "-", "0"].map((key) => pressed(key, "lane"))).toEqual([null, null, null]);
  expect(registryProblems([...SONG_KEYS, ...PLACE_KEYS, ...SONGS])).toEqual([]);
});
