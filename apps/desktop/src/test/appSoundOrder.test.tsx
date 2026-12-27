// 音を探す欄: 打った言葉・フォルダの操作・ほかの仕事が重なっても、欄に出ることは 1 つで、いまの言葉のものである。
import { act, fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import type { Job, SoundIndex } from "../types";
import { answering, endJob, external, renderApp, serve, tellJob } from "./appHarness";
import { app } from "./appRole";
import { settled } from "./chainHarness";
import { press } from "./screenSteps";
import {
  DRUMS,
  holdSearch,
  indexedShelf,
  listed,
  LOOPS,
  openSounds,
  searchBox,
  searchFinds,
  shelfBecomes,
  sound,
  soundApp,
  soundRequests,
  tellScan,
  typeWords,
} from "./soundScene";

vi.mock(import("../api"));

const job = (kind: Job["kind"], id: string): Job => ({ id, kind, state: "running", done_bytes: 0 });
const IMPORT = job("import", "00000000000000a1.7");
const SCAN = job("scan", "00000000000000a1.8");
const panel = () => screen.getByRole("region", { name: "音を探す" }).textContent;
const bar = () => within(screen.getByRole("contentinfo"));

beforeEach(() => {
  serve();
  shelfBecomes(indexedShelf({ [DRUMS]: [sound("Kick.wav"), sound("Snare.wav")] }));
  answering(soundApp);
});

test("the sounds of the words before are not shown under new words, neither while asking nor while waiting", async () => {
  await renderApp();
  await openSounds();
  const deliver = holdSearch();
  await typeWords("kick");
  expect(listed()).toEqual([]);
  expect(panel()).toContain("読んでいます…");
  deliver();
  await settled();
  expect(listed()).toEqual(["Kick.wav"]);
  await typeWords("zzz");
  expect(panel()).toContain("その言葉を含む音はありません");
  tellJob(IMPORT);
  await typeWords("kick");
  expect(panel()).toContain("待っています");
  expect(panel()).not.toContain("ありません");
});

test("a folder that cannot be read is not called empty", async () => {
  const problem = "No such file or directory (os error 2)";
  answering(
    searchFinds({
      folders: [{ path: DRUMS, state: "missing", problem }],
      index: { state: "ready", sounds: 0 },
      page: { sounds: [], matched: 0 },
    }),
  );
  await renderApp();
  await openSounds();
  expect(panel()).toContain("が見つかりません");
  expect(panel()).not.toContain("音はありません");
});

test.each<[string, SoundIndex]>([
  ["damaged", { state: "damaged", problem: "bad" }],
  ["of another version", { state: "other_version" }],
])("nothing is listed from an index that is %s", async (_, index) => {
  const page = { sounds: [sound("Kick.wav")], matched: 1 };
  answering(searchFinds({ folders: [{ path: DRUMS, state: "unscanned" }], index, page }));
  await renderApp();
  await openSounds();
  expect(listed()).toEqual([]);
  expect(panel()).toContain("作り直します");
});

test("each row says its place in the whole list", async () => {
  await renderApp();
  await openSounds();
  const places = Array.from(document.querySelectorAll("li.sound-row"), (row) => row.getAttribute("aria-posinset"));
  expect(places).toEqual(["1", "2"]);
});

test("a folder that is added again brings its sounds back without a scan", async () => {
  await renderApp();
  await openSounds();
  await press("Drums を、探すフォルダから外す");
  await settled();
  expect(listed()).toEqual([]);
  vi.mocked(api.pickFolder).mockResolvedValueOnce(DRUMS);
  await press("フォルダを足す…");
  await settled();
  expect(listed()).toEqual(["Kick.wav", "Snare.wav"]);
  expect(soundRequests().filter(({ op }) => op === "sound_scan")).toEqual([]);
});

test("a folder that was added during a search stays", async () => {
  await renderApp();
  await openSounds();
  const old = soundApp({ op: "sound_search", words: "kick" }, app.current);
  answering({ started: SCAN.id });
  await typeWords("kick");
  answering(soundApp);
  vi.mocked(api.pickFolder).mockResolvedValueOnce(LOOPS);
  await press("フォルダを足す…");
  await settled();
  expect(panel()).toContain("Loops");
  endJob(SCAN.id, { op: "sound_search", words: "kick" }, old);
  await settled();
  expect(panel()).toContain("Loops");
  expect(listed()).toEqual(["Kick.wav"]);
});

test("a scan and an import at the same time can both be stopped from the bar below", async () => {
  await renderApp();
  tellJob(IMPORT);
  tellScan(SCAN, IMPORT);
  for (const [name, { id }] of [
    ["音声ファイルの取り込み", IMPORT],
    ["音のフォルダの確認", SCAN],
  ] as const) {
    const one = within(bar().getByRole("group", { name }));
    one.getByRole("button", { name: "やめる" }).click();
    // oxlint-disable-next-line no-await-in-loop -- 1 つ押して、送られた依頼を見てから、次を押す
    await settled();
    expect(vi.mocked(api.execute).mock.calls.at(-1)?.[0]).toEqual({ op: "job_cancel", job: id });
  }
});

const lineBelow = () => document.querySelector(".status .line")?.textContent;
const resultBelow = () => document.querySelector(".status .result")?.textContent;

test("what the panel reads by itself leaves the user's line below, even when it fails", async () => {
  await renderApp();
  await openSounds();
  await typeWords("kick");
  expect(lineBelow()).toContain("kick");
  answering({ kind: "rejected", message: "the disk is away" });
  external({}, { op: "sound_scan" });
  await settled();
  expect(panel()).toContain("the disk is away");
  expect(listed(), "前の一覧を、いまのものに見せない").toEqual([]);
  expect([lineBelow(), resultBelow()]).toEqual(["$ aoto --live sound-scan", "ok · CLI から"]);
});

test("after the panel was closed nothing is searched, neither after a wait nor after a scan", async () => {
  await renderApp();
  await openSounds();
  answering({ started: SCAN.id });
  await press("調べ直す");
  answering(soundApp);
  tellJob(IMPORT);
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  fireEvent.change(searchBox(), { target: { value: "kick" } });
  fireEvent.click(screen.getByRole("button", { name: "音を探す欄を閉じる" }));
  const before = soundRequests().length;
  tellJob(null);
  endJob(SCAN.id, { op: "sound_scan" }, { kind: "cancelled", message: "stopped" });
  await act(() => vi.advanceTimersByTimeAsync(700));
  vi.useRealTimers();
  expect(soundRequests()).toHaveLength(before);
  await openSounds();
  expect(listed()).toEqual(["Kick.wav"]);
});

test("characters that would turn or break the text are shown as marks, and the request keeps the real path", async () => {
  const path = "/Volumes/音\n素材\u202Egnp";
  shelfBecomes(indexedShelf({ [path]: [sound("a\u202Evaw.wav", path)] }));
  await renderApp();
  await openSounds();
  const region = screen.getByRole("region", { name: "音を探す" });
  const titles = Array.from(region.querySelectorAll("[title]"), (item) => item.getAttribute("title"));
  expect(`${region.textContent}${titles.join("")}`).not.toMatch(/\u202E|音\n/u);
  expect(region.textContent).toContain("a⟨U+202E⟩vaw.wav");
  await press("音⟨U+000A⟩素材⟨U+202E⟩gnp を、探すフォルダから外す");
  await settled();
  expect(soundRequests()).toContainEqual({ op: "sound_folder_remove", path });
  expect(lineBelow()).toBe("$ aoto --live sound-folder-remove $'/Volumes/音\\x0a素材\\xe2\\x80\\xaegnp'");
});
