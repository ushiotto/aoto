// 音を探す欄: フォルダを足す・調べる・外す、探す、開け閉め。続きを読むことと、ほかの仕事は appSoundPages.test.tsx。
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import type { Request } from "../types";
import { answering, endJob, external, holdNextAnswer, NEXT_DOC, renderApp, serve } from "./appHarness";
import { app } from "./appRole";
import { settled } from "./chainHarness";
import { button, press } from "./screenSteps";
import {
  DRUMS,
  indexedShelf,
  listed,
  LOOPS,
  openSounds,
  refusingOnly,
  searchBox,
  shelfBecomes,
  sound,
  soundApp,
  soundRequests,
  typeWords,
} from "./soundScene";

vi.mock(import("../api"));

const KIT = { [DRUMS]: [sound("Kick.wav"), sound("Snare.wav")], [LOOPS]: [sound("Amen.wav", LOOPS)] };
const SEARCH = { op: "sound_search", limit: 500 } as const;
beforeEach(() => {
  serve();
  shelfBecomes(indexedShelf(KIT));
  answering(soundApp);
});

const panel = () => screen.queryByRole("region", { name: "音を探す" });
const escape = async () => {
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  await settled();
};

test("opening the panel searches once, and that answer fills everything", async () => {
  await renderApp();
  expect(soundRequests()).toEqual([]);
  await openSounds();
  expect(soundRequests()).toEqual([SEARCH]);
  expect(listed()).toEqual(["Kick.wav", "Snare.wav", "Amen.wav"]);
  expect(screen.getByText("3 個")).toBeTruthy();
  expect(document.activeElement).toBe(searchBox());
});

test("the first folder is added, then scanned only when asked, and the focus is already on that button", async () => {
  shelfBecomes({ disk: KIT });
  vi.mocked(api.pickFolder).mockResolvedValue(DRUMS);
  await renderApp();
  await openSounds();
  expect(panel()?.textContent).toContain("音の入ったフォルダを選んでください");
  await press("フォルダを足す…");
  await settled();
  expect(soundRequests()).toEqual([SEARCH, { op: "sound_folder_add", path: DRUMS }, SEARCH]);
  expect(document.activeElement).toBe(await button("いま調べる"));
  expect(panel()?.textContent).toContain("まだ調べていません");
  await press("いま調べる");
  await settled();
  expect(soundRequests().slice(3)).toEqual([{ op: "sound_scan" }, SEARCH]);
  expect(listed()).toEqual(["Kick.wav", "Snare.wav"]);
  await button("調べ直す");
});

test("a folder that was not chosen, or could not be added, changes nothing and says so", async () => {
  await renderApp();
  await openSounds();
  vi.mocked(api.pickFolder).mockResolvedValueOnce(null);
  await press("フォルダを足す…");
  await settled();
  expect(soundRequests()).toEqual([SEARCH]);
  vi.mocked(api.pickFolder).mockResolvedValueOnce("/Volumes/Gone");
  answering(refusingOnly("sound_folder_add", { kind: "rejected", message: "the folder is not there" }));
  await press("フォルダを足す…");
  expect((await screen.findByRole("alert")).textContent).toContain("the folder is not there");
  expect(listed()).toHaveLength(3);
  vi.mocked(api.pickFolder).mockRejectedValueOnce(new Error("no dialog"));
  await press("フォルダを足す…");
  await waitFor(() => {
    expect(screen.getByRole("alert").textContent).toContain("no dialog");
  });
  expect(await button("フォルダを足す…")).toHaveProperty("disabled", false);
});

test("the sounds of a removed folder leave the list", async () => {
  await renderApp();
  await openSounds();
  await press("Drums を、探すフォルダから外す");
  await settled();
  expect(soundRequests().slice(1)).toEqual([{ op: "sound_folder_remove", path: DRUMS }, SEARCH]);
  expect(listed()).toEqual(["Amen.wav"]);
  expect(panel()?.contains(document.activeElement)).toBe(true);
});

test("a folder is removed at once while a page is being read, and its sounds do not come back", async () => {
  await renderApp();
  await openSounds();
  const old = soundApp({ op: "sound_search", words: "kick" }, app.current);
  const id = "00000000000000a1.7";
  answering({ started: id });
  await typeWords("kick");
  answering(soundApp);
  await press("Drums を、探すフォルダから外す");
  endJob(id, { op: "sound_search", words: "kick" }, old);
  await settled();
  const sent = soundRequests().slice(2);
  expect(sent.map(({ op }) => op)).toEqual(["sound_folder_remove", "sound_search"]);
  expect(listed()).toEqual([]);
});

test("typing searches, and the line below is the same search in the CLI", async () => {
  await renderApp();
  await openSounds();
  await typeWords("kick");
  expect(listed()).toEqual(["Kick.wav"]);
  expect(screen.getByText(/^\$ aoto --live sound-search/u).textContent).toBe(
    "$ aoto --live sound-search --limit=500 kick",
  );
  await typeWords("zzz");
  expect(listed()).toEqual([]);
  expect(screen.getByText("その言葉を含む音はありません")).toBeTruthy();
});

test("Escape clears the words first, then closes the panel and goes back to its button", async () => {
  await renderApp();
  await openSounds();
  await typeWords("kick");
  await escape();
  expect(searchBox()).toHaveProperty("value", "");
  expect(listed()).toHaveLength(3);
  expect(document.activeElement).toBe(searchBox());
  await escape();
  expect(panel()).toBeNull();
  expect(document.activeElement).toBe(await button("音を探す"));
});

test("the panel takes turns with the panel of a track", async () => {
  await renderApp();
  await press("Bass のデバイスチェーン");
  await openSounds();
  expect(screen.queryByRole("region", { name: "デバイスチェーン" })).toBeNull();
  await press("Bass のデバイスチェーン");
  expect(panel()).toBeNull();
  expect(screen.getByRole("region", { name: "デバイスチェーン" })).toBeTruthy();
  await openSounds();
  await press("音を探す欄を閉じる");
  expect(screen.queryByRole("region", { name: "デバイスチェーン" })).toBeNull();
});

test("the panel and its words outlive the document", async () => {
  await renderApp();
  await openSounds();
  await typeWords("kick");
  act(() => {
    external({ document: NEXT_DOC, revision: 0 }, { op: "new" });
  });
  await settled();
  expect(searchBox()).toHaveProperty("value", "kick");
  expect(listed()).toEqual(["Kick.wav"]);
});

const tell = async (request: Request) => {
  act(() => {
    external({}, request);
  });
  await settled();
};

test("a change from the CLI is searched again while the panel is open, and not while it is closed", async () => {
  await renderApp();
  await openSounds();
  shelfBecomes(indexedShelf({ [LOOPS]: [sound("Think.wav", LOOPS)] }));
  await tell({ op: "sound_scan" });
  expect(listed()).toEqual(["Think.wav"]);
  await press("音を探す欄を閉じる");
  const before = soundRequests().length;
  await tell({ op: "sound_scan" });
  expect(soundRequests()).toHaveLength(before);
});

test("a list that cannot be read says why, and is read again on request", async () => {
  answering({ kind: "rejected", message: "sounds.json is damaged" });
  await renderApp();
  await openSounds();
  expect(screen.getByRole("alert").textContent).toContain("sounds.json is damaged");
  expect(panel()?.textContent).not.toContain("音はありません");
  answering(soundApp);
  await press("もう 1 度探す");
  await settled();
  expect(listed()).toHaveLength(3);
  expect(screen.queryByRole("alert")).toBeNull();
});

test("the panel that was closed while an answer was on its way takes it quietly", async () => {
  await renderApp();
  await openSounds();
  vi.mocked(api.pickFolder).mockResolvedValue("/Volumes/Sound/New");
  const deliver = holdNextAnswer();
  await press("フォルダを足す…");
  await settled();
  await press("音を探す欄を閉じる");
  const focused = document.activeElement;
  deliver();
  await settled();
  expect(document.activeElement).toBe(focused);
  await openSounds();
  expect(panel()?.textContent).toContain("まだ調べていないフォルダがあります");
});
