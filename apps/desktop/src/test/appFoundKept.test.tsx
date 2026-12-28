// 見つけた音の取り込みで分かっていることは、欄ではなく文書のもの: 欄を閉じても、別のものが増えても、取り違えない。
import { act, fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { Project } from "../types";
import { answering, endJob, external, renderApp, requests, serve } from "./appHarness";
import { settled } from "./chainHarness";
import { clip, project, track, view } from "./fixtures";
import { FOUND_SONG, foundApp, foundBut } from "./foundScene";
import { press } from "./screenSteps";
import { scrollIntoView } from "./scrolling";
import { DRUMS, indexedShelf, openSounds, shelfBecomes, sound, typeWords } from "./soundScene";

vi.mock(import("../api"));

const TRACK = "新しいトラック › シーン 1";
const JOB = "00000000000000a1.9";
const audio = (id: number, filled: boolean) =>
  track({ id, name: "Voice", role: "audio", devices: [], clips: [filled ? clip({ id: id + 50 }) : null, null] });
const songOf = (...tracks: Project["tracks"]) => project({ tracks });

const imports = () => requests().filter(({ op }) => op === "asset_import");
const targets = () => within(screen.getByRole("group", { name: "取り込む行き先" }));
const told = () => document.querySelector(".found-sound :is([role=alert], output)")?.textContent;
const choose = async (name: RegExp) => {
  fireEvent.click(screen.getByRole("option", { name }));
  await settled();
};
const rescanned = async () => {
  external({}, { op: "sound_scan" });
  await settled();
};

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
  await choose(/Kick/u);
  scrollIntoView.mockClear();
});

test("a new file at the same place is not the one that was imported", async () => {
  await press("取り込むだけ");
  await settled();
  expect(told()).toBe("取り込みました");
  shelfBecomes(indexedShelf({ [DRUMS]: [{ ...sound("Kick.wav"), seen: "another" }] }));
  await rescanned();
  await choose(/Kick/u);
  expect(targets().getByRole("button", { name: TRACK })).toBeTruthy();
  expect(told()).toBeUndefined();
});

test("enter imports nothing while the buttons are dimmed", async () => {
  answering(foundBut("sound_outline", { kind: "sound_gone", message: "gone" }));
  await choose(/Snare/u);
  fireEvent.keyDown(screen.getByRole("listbox", { name: "見つけた音" }), { key: "Enter" });
  await settled();
  expect(imports()).toEqual([]);
});

test("the slot that is shown is the one the app names, not the newest track", async () => {
  answering(foundBut("asset_import", { started: JOB }));
  await press(TRACK);
  await settled();
  const after = songOf(audio(12, false), audio(30, true), audio(40, false));
  endJob(JOB, { op: "asset_import", path: "" }, { project: after, imported: { asset: 1, track: 30, scene: 1 } });
  await settled();
  expect(scrollIntoView.mock.contexts).toEqual([document.querySelector('[data-slot="30/1"]')]);
});

test("closing the panel forgets neither the running import nor its end", async () => {
  answering(foundBut("asset_import", { started: JOB }));
  await press(TRACK);
  await press("音を探す欄を閉じる");
  await openSounds();
  expect(told()).toContain("取り込んでいます");
  await press(TRACK);
  fireEvent.keyDown(screen.getByRole("listbox", { name: "見つけた音" }), { key: "Enter" });
  await settled();
  expect(imports()).toHaveLength(1);
  // ほかの音を選んでも、押せないわけが分かる。
  await choose(/Snare/u);
  expect(targets().getByRole("button", { name: TRACK }).title).toContain("前の取り込み");
  await press("音を探す欄を閉じる");
  const after = songOf(audio(12, false), audio(30, true));
  endJob(JOB, { op: "asset_import", path: "" }, { project: after, imported: { asset: 1, track: 30, scene: 1 } });
  await settled();
  expect(scrollIntoView.mock.contexts).toEqual([document.querySelector('[data-slot="30/1"]')]);
  await openSounds();
  expect(targets().getByRole("button", { name: TRACK })).toHaveProperty("disabled", false);
});

test("the end of an import in the document before says nothing about the one in this", async () => {
  const other = "00000000000000b2.0";
  const next = "00000000000000b2.1";
  answering(foundBut("asset_import", { started: JOB }));
  await press("取り込むだけ");
  // 仕事になったという答えが、先に届いている。
  await settled();
  external({ document: other }, { op: "show" });
  await settled();
  expect(told(), "前の文書のこと").toBeUndefined();
  answering(foundBut("asset_import", { started: next }));
  await press("取り込むだけ");
  expect(told()).toContain("取り込んでいます");
  endJob(JOB, { op: "asset_import", path: "" }, { kind: "replaced", message: "another document" });
  await settled();
  expect(told()).toContain("取り込んでいます");
  expect(targets().getByRole("button", { name: TRACK })).toHaveProperty("disabled", true);
});

test("words that come back do not bring the old choice back", async () => {
  await typeWords("snare");
  await typeWords("");
  expect(screen.getByRole("option", { name: /Kick/u })).toBeTruthy();
  expect(screen.queryByRole("region", { name: "選んだ音" })).toBeNull();
});

test("a search that failed leaves nothing to import, until it is made again", async () => {
  answering(foundBut("sound_search", { kind: "not_answering", message: "no" }));
  await rescanned();
  expect(screen.queryByRole("listbox", { name: "見つけた音" })).toBeNull();
  expect(screen.queryByRole("group", { name: "取り込む行き先" })).toBeNull();
  expect(told()).toContain("もう 1 度探してください");
  answering(foundApp);
  await press("もう 1 度探す");
  await settled();
  expect(targets().getByRole("button", { name: TRACK })).toBeTruthy();
});
