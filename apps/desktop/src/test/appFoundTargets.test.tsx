// 見つけた音の行き先が、名前を出してから押すまで・押してから終わるまでに変わったとき。
import { act, fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { Project } from "../types";
import { answering, endJob, external, NEXT_DOC, renderApp, requests, serve } from "./appHarness";
import { settled } from "./chainHarness";
import { clip, project, track, view } from "./fixtures";
import { FOUND_SONG, foundApp, foundBut } from "./foundScene";
import { button, press } from "./screenSteps";
import { scrollIntoView } from "./scrolling";
import { DRUMS, indexedShelf, openSounds, shelfBecomes, sound } from "./soundScene";

vi.mock(import("../api"));

const SLOT = "Voice › シーン 1";
const TRACK = "新しいトラック › シーン 1";
const CUT = "切り分ける › シーン 1";
const JOB = "00000000000000a1.9";
const voice = (change: Parameters<typeof track>[0] = {}) =>
  track({ id: 12, name: "Voice", role: "audio", devices: [], clips: [null, null], ...change });
const songOf = (...tracks: Project["tracks"]) => project({ tracks });

const imports = () => requests().filter(({ op }) => op === "asset_import");
const targets = () => within(screen.getByRole("group", { name: "取り込む行き先" }));
const told = () => document.querySelector(".found-sound :is([role=alert], output)")?.textContent;
const list = () => screen.getByRole("listbox", { name: "見つけた音" });

/** 空のスロットと、はじめの音を選んだところ。 */
beforeEach(async () => {
  serve(view({ project: FOUND_SONG }));
  shelfBecomes(indexedShelf({ [DRUMS]: [sound("Kick.wav"), sound("Snare.wav")] }));
  answering(foundApp);
  await renderApp();
  act(() => {
    screen.getByRole("main").focus();
  });
  fireEvent.keyDown(screen.getByRole("main"), { key: "ArrowDown" });
  await openSounds();
  fireEvent.click(screen.getByRole("option", { name: /Kick/u }));
  await settled();
  await button(SLOT);
  scrollIntoView.mockClear();
});

test.each<[string, Project, string, string]>([
  ["the slot was filled", songOf(voice({ clips: [clip({ id: 5 }), null] })), SLOT, "もう空ではない"],
  ["the track was deleted", songOf(), SLOT, "もう空ではないか、無くなっています"],
  ["the track is of another kind", songOf(voice({ role: "track" })), SLOT, "もう空ではないか"],
  ["the scene was deleted", { ...FOUND_SONG, scenes: FOUND_SONG.scenes.slice(1) }, TRACK, "シーンは、もうありません"],
  [
    "the scene of the kit is gone",
    { ...FOUND_SONG, scenes: FOUND_SONG.scenes.slice(1) },
    CUT,
    "シーンは、もうありません",
  ],
])("before the window heard that %s, a press imports nothing and says why", async (_, now, name, why) => {
  external({ project: now, revision: 1 }, { op: "show" }, false);
  await press(name);
  await settled();
  expect(told()).toContain(why);
  expect(imports()).toEqual([]);
});

test("another document with the same tracks is not the one that was named", async () => {
  external({ document: NEXT_DOC }, { op: "show" }, false);
  await press(SLOT);
  await settled();
  expect(imports()).toEqual([]);
});

test("a target that goes while the file is copied is the app's to refuse, and the next import can start", async () => {
  answering(foundBut("asset_import", { started: JOB }));
  await press(SLOT);
  await press(TRACK);
  fireEvent.keyDown(list(), { key: "Enter" });
  await settled();
  expect(imports(), "1 つめが終わるまで、次は始めない").toHaveLength(1);
  endJob(JOB, { op: "asset_import", path: "" }, { kind: "cancelled", message: "the slot was filled" });
  await settled();
  expect(told()).toBe("やめました。何も変わっていません");
  answering(foundApp);
  await press(TRACK);
  await settled();
  expect(imports()).toHaveLength(2);
});

test("a result goes with its sound: it is not said of the next one", async () => {
  answering(foundBut("asset_import", { started: JOB }));
  await press(TRACK);
  fireEvent.click(screen.getByRole("option", { name: /Snare/u }));
  await settled();
  endJob(JOB, { op: "asset_import", path: "" }, { project: FOUND_SONG });
  await settled();
  expect(told()).toBeUndefined();
});

test("the new slot is scrolled into sight, and the focus stays with the list", async () => {
  const after = songOf(voice(), voice({ id: 30, clips: [clip({ id: 5 }), null] }));
  answering(foundBut("asset_import", { project: after, imported: { asset: 1, track: 30, scene: 1 } }));
  await press(TRACK);
  await settled();
  expect(scrollIntoView.mock.contexts).toEqual([document.querySelector('[data-slot="30/1"]')]);
  expect(document.activeElement).toBe(list());
  answering(foundBut("asset_import", { imported: { asset: 2 } }));
  await press("取り込むだけ");
  await settled();
  expect(scrollIntoView.mock.contexts).toHaveLength(1);
});

test("a kit made from the sound is chosen, says its slices, and the focus stays with the list", async () => {
  const after = songOf(voice(), track({ id: 30, name: "Kick (sliced)", clips: [clip({ id: 5 }), null] }));
  answering(foundBut("asset_import", { project: after, imported: { asset: 1, track: 30, scene: 1, slices: 10 } }));
  await press(CUT);
  await settled();
  expect(imports().at(-1)).toMatchObject({ into: { type: "sliced", scene: { id: 1 }, by: { type: "hits" } } });
  expect(told()).toBe("切り分けました: 10 枚");
  expect(document.querySelector('.clip.selected[data-slot="30/1"]')).not.toBeNull();
  expect(document.activeElement).toBe(list());
});

test("a sound with nothing to slice stays, and says where else it can go", async () => {
  answering(foundBut("asset_import", { kind: "nothing_to_slice", message: "a single hit" }));
  await press(CUT);
  await settled();
  expect(told()).toContain("ドラムのパッド");
  for (const one of targets().getAllByRole("button")) expect(one).toHaveProperty("disabled", false);
});

test("a file known to be gone cannot be imported, and says so on the buttons", async () => {
  answering(foundBut("sound_outline", { kind: "sound_gone", message: `${DRUMS}/Snare.wav: gone` }));
  fireEvent.click(screen.getByRole("option", { name: /Snare/u }));
  await settled();
  const why = "音のファイルがありません。調べ直してください";
  expect(told()).toBe(why);
  for (const one of targets().getAllByRole("button")) {
    expect(one).toHaveProperty("disabled", true);
    expect(one.title).toBe(why);
  }
});
