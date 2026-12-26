// 音声の設定の Lib: ライブラリのフォルダを見せる、選ぶ、既定に戻す、読めない理由を言う。
import { screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import * as api from "../api";
import { external, NEXT_DOC, seen } from "./appHarness";
import {
  chainPreset,
  click,
  ENTRIES,
  listReads,
  names,
  openChainPresets,
  openLibrary,
  shelfRequests,
  SONG,
} from "./presetScene";

vi.mock(import("../api"));

const openFolder = async () => {
  await click("音声の設定");
  await click("Lib");
};
const pane = () => screen.getByRole("region", { name: "音声の設定" });

test("the settings show where the library is, choose another folder, and go back to the default", async () => {
  await openLibrary();
  await openFolder();
  expect(pane().textContent).toContain("/Users/me/Music/aoto");
  vi.mocked(api.pickFolder).mockResolvedValue(null);
  await click("フォルダを選ぶ…");
  expect(shelfRequests()).toEqual([]);
  vi.mocked(api.pickFolder).mockResolvedValue("/Volumes/Sound");
  await click("フォルダを選ぶ…");
  await click("既定に戻す");
  expect(shelfRequests()).toEqual([
    { op: "library_set", folder: "/Volumes/Sound", ...seen(0) },
    { op: "library_set", folder: null, ...seen(0) },
  ]);
  expect(listReads()).toBe(3);
  expect(pane().textContent).toContain("中身は動かしていません");
});

test("a folder that cannot be read or chosen says why, and the document may change while choosing", async () => {
  await openLibrary({ kind: "rejected", message: "library.json cannot be read" });
  await openFolder();
  expect(pane().textContent).toContain("library.json cannot be read");
  expect(pane().textContent).toContain("消したわけではありません");
  vi.mocked(api.pickFolder).mockRejectedValue(new Error("no dialog"));
  await click("フォルダを選ぶ…");
  expect(pane().textContent).toContain("no dialog");
  vi.mocked(api.pickFolder).mockImplementation(() => {
    external({ project: SONG, document: NEXT_DOC }, { op: "new" }, false);
    return Promise.resolve("/Volumes/Sound");
  });
  await click("フォルダを選ぶ…");
  expect(shelfRequests()).toEqual([]);
  expect(document.querySelector("footer")?.textContent).toContain("別の文書");
});

test("the list and the settings show the same library", async () => {
  await openLibrary([...ENTRIES, chainPreset({ name: "More" })]);
  await openChainPresets();
  await openFolder();
  await click("既定に戻す");
  expect(names()).toContain("More");
});
