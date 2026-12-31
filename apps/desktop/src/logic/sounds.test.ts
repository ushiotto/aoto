import { expect, test } from "vitest";
import { UNFILTERED } from "./soundFilter";
import type { DiskRefusal, SoundEntry, SoundFolder, SoundIndex, SoundReport } from "../types";
import type { SoundList } from "./soundPages";
import {
  addFolder,
  countText,
  folderText,
  foundText,
  guideText,
  lengthText,
  missingTexts,
  needsScan,
  removeFolder,
  searchRequest,
  soundRow,
} from "./sounds";

const DRUMS = "/Volumes/Sound/Drums";
const folder = (change: Partial<SoundFolder> = {}): SoundFolder => ({
  path: DRUMS,
  state: "scanned",
  found: { sounds: 1234, unusable: 0, gave_up: 0, left_out: [] },
  ...change,
});
const UNSCANNED: SoundFolder = { path: "/Volumes/Sound/New", state: "unscanned" };
const report = (change: Partial<SoundReport> = {}): SoundReport => ({
  folders: [folder()],
  index: { state: "ready", sounds: 1234 },
  ...change,
});
const entry = (change: Partial<SoundEntry> = {}): SoundEntry => ({
  path: `${DRUMS}/909/Kick 1.wav`,
  folder: DRUMS,
  seen: "1",
  bytes: 100,
  shape: { channels: 2, sample_rate: 44_100, frames: 22_050 },
  ...change,
});

test("the requests say what was asked, and no document", () => {
  expect(addFolder(DRUMS)).toEqual({ op: "sound_folder_add", path: DRUMS });
  expect(removeFolder(DRUMS)).toEqual({ op: "sound_folder_remove", path: DRUMS });
  expect(searchRequest("", UNFILTERED)).toEqual({ op: "sound_search", limit: 500 });
  expect(searchRequest("kick ", UNFILTERED, "500-ab")).toEqual({
    op: "sound_search",
    words: "kick ",
    limit: 500,
    after: "500-ab",
  });
});

test("numbers are grouped by three digits", () => {
  expect([0, 999, 1000, 100_000, 1_234_567].map((count) => countText(count))).toEqual([
    "0",
    "999",
    "1,000",
    "100,000",
    "1,234,567",
  ]);
});

test("a folder says how far it was looked at", () => {
  expect(folderText(folder())).toBe("1,234 個");
  expect(folderText(UNSCANNED)).toBe("まだ調べていない");
  expect(folderText(folder({ state: "missing", problem: "gone" }))).toBe("読めない (前に調べた 1,234 個)");
});

test.each<[Pick<SoundFolder, "why">, string]>([
  [{ why: "gone" }, "Drums が見つかりません。つないでから"],
  [{ why: "not_allowed" }, "Drums を読む許可がありません。システム設定の"],
  [{ why: "forbidden" }, "Drums を読む許可がありません。フォルダのアクセス権"],
  [{ why: "other" }, "Drums を読めません: it is odd"],
  [{}, "Drums を読めません: it is odd"],
])("a folder that failed for the reason %o says what to do", (why, says) => {
  const missing = folder({ state: "missing", problem: "it is odd", ...why });
  expect(missingTexts([folder(), missing])).toEqual([expect.stringContaining(says)]);
});

const away = (name: string, problem: string, why: DiskRefusal) =>
  folder({ path: `/Volumes/${name}`, state: "missing", problem, why });

test("folders that failed for the same reason are told together", () => {
  const texts = missingTexts([
    away("A", "x", "gone"),
    away("B", "it is a link", "other"),
    away("C", "y", "gone"),
    away("D", "it is odd", "other"),
  ]);
  expect(texts).toHaveLength(2);
  expect(texts[0]).toContain("A ほか 1 個のフォルダが見つかりません");
  expect(texts[1]).toBe("B ほか 1 個のフォルダを読めません: it is a link");
});

test.each([
  ["no folder", report({ folders: [] }), false, "フォルダを足す…", false],
  ["never scanned", report({ index: { state: "missing" }, folders: [UNSCANNED] }), false, "まだ調べていません", true],
  ["the first scan", report({ index: { state: "missing" }, folders: [UNSCANNED] }), true, "終わると、ここに", true],
  ["a scan over an old index", report(), true, "前に調べたときのもの", false],
  ["a folder that is new", report({ folders: [folder(), UNSCANNED] }), false, "まだ調べていないフォルダ", true],
  ["a damaged index", report({ index: { state: "damaged", problem: "x" } }), false, "作り直します", true],
  ["an index of another version", report({ index: { state: "other_version" } }), false, "作り直します", true],
])("with %s, the panel says what to do", (_, given, scanning, says, scan) => {
  expect(guideText(given, scanning)).toContain(says);
  expect(needsScan(given)).toBe(scan);
});

test("with everything looked at, there is nothing to say", () => {
  expect(guideText(report(), false)).toBeNull();
  expect(needsScan(report({ folders: [] }))).toBe(false);
});

const gone = (sounds: number) => folder({ state: "missing", found: { sounds, unusable: 0, gave_up: 0, left_out: [] } });

test("one line says how the search stands, and an empty result whether the words were the reason", () => {
  const list = (change: Partial<SoundList>): SoundList => ({
    report: report(),
    words: "",
    filter: UNFILTERED,
    sounds: [],
    matched: 0,
    state: "settled",
    ...change,
  });
  expect(foundText(list({ matched: 1200 }), false)).toBe("1,200 個");
  expect(foundText(list({ words: "kick" }), false)).toBe("その言葉を含む音はありません");
  expect(foundText(list({ words: "kick", filter: { ...UNFILTERED, rate: "r96" } }), false)).toContain("絞っています");
  expect(foundText(list({ words: " " }), false)).toBe("調べたフォルダに、音はありません");
  expect(foundText(list({}), true), "調べているうちは、無いと言わない").toBe("0 個");
  expect(foundText(list({ state: "asking", report: null }), false)).toBe("読んでいます…");
  expect(foundText(list({ state: { why: "no" }, matched: 3 }), false)).toBeNull();
  const index: SoundIndex = { state: "missing" };
  expect(foundText(list({ report: report({ index }) }), false)).toBeNull();
  expect(foundText(list({ words: "zzz", report: report({ folders: [gone(4)] }) }), false)).toBe("0 個");
  expect(foundText(list({ report: report({ folders: [gone(0)] }) }), false)).toBeNull();
});

test("a length is short below ten seconds, and minutes above", () => {
  expect(lengthText(22_050, 44_100)).toBe("0.50 s");
  expect(lengthText(48_000 * 10, 48_000)).toBe("0:10");
  expect(lengthText(48_000 * 125 + 47_999, 48_000)).toBe("2:05");
  expect(lengthText(100, 0)).toBe("1:40");
});

test("a row says where the sound is, and why it cannot be used", () => {
  expect(soundRow(entry())).toEqual({
    name: "Kick 1.wav",
    place: "Drums/909",
    detail: "0.50 s",
    dim: false,
    title: `${DRUMS}/909/Kick 1.wav\n0.50 s, 44100 Hz, 2 ch`,
  });
  expect(soundRow(entry({ path: `${DRUMS}/Kick.wav` })).place).toBe("Drums");
  const { shape: _, ...shapeless } = entry();
  expect(soundRow({ ...shapeless, problem: "broken" })).toMatchObject({
    detail: "壊れている",
    dim: true,
    title: `${DRUMS}/909/Kick 1.wav\n壊れている`,
  });
  expect(soundRow(entry({ missing: true }))).toMatchObject({ detail: "0.50 s", dim: true });
});
