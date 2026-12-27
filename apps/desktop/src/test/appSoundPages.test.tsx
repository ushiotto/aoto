// 音を探す欄: 長い一覧の続きを読むことと、ほかの仕事と並んで進むこと。
import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { ROW_HEIGHT } from "../logic/sounds";
import type { Job } from "../types";
import { answering, endJob, renderApp, serve, tellJob } from "./appHarness";
import { isRead } from "./appRole";
import { settled } from "./chainHarness";
import { button, press } from "./screenSteps";
import {
  DRUMS,
  holdSearch,
  indexedShelf,
  listed,
  openSounds,
  shelfBecomes,
  sound,
  soundApp,
  soundRequests,
  tellScan,
  typeWords,
} from "./soundScene";

vi.mock(import("../api"));

const job = (change: Partial<Job> = {}): Job => ({
  id: "00000000000000a1.7",
  kind: "scan",
  state: "running",
  done_bytes: 0,
  ...change,
});
const many = (of: string, count: number) => Array.from({ length: count }, (_, at) => sound(`${of} ${String(at)}.wav`));
const line = () => document.querySelector(".status .line")?.textContent;
const panel = () => screen.queryByRole("region", { name: "音を探す" });

beforeEach(() => {
  serve();
  shelfBecomes(indexedShelf({ [DRUMS]: [sound("Kick.wav"), sound("Snare.wav")] }));
  answering(soundApp);
});

/** 行の一覧を `top` まで送る。 */
const scrollTo = async (top: number) => {
  const list = screen.getByRole("listbox", { name: "見つけた音" });
  list.scrollTop = top;
  fireEvent.scroll(list);
  await settled();
};

test("of a hundred thousand sounds, only the rows in view are drawn, and the rest is read as it is reached", async () => {
  shelfBecomes(indexedShelf({ [DRUMS]: many("Kick", 100_000) }));
  await renderApp();
  await openSounds();
  expect(panel()?.querySelector("output")?.textContent).toBe("100,000 個");
  expect(soundRequests()).toHaveLength(1);
  expect(document.querySelectorAll(".sound-row").length).toBeLessThan(40);
  const spacers = Array.from(document.querySelectorAll<HTMLElement>(".sound-list > [aria-hidden]"), (item) =>
    Number(item.style.height.replace("px", "")),
  );
  // jsdom は、長さを 6 桁に丸めて書く (描かない行の正確な高さは、logic/rowWindow.test.ts)。
  const hidden = 100_000 - document.querySelectorAll(".sound-row").length;
  expect(spacers.reduce((sum, height) => sum + height, 0)).toBeCloseTo(hidden * ROW_HEIGHT, -2);

  const deliver = holdSearch();
  await scrollTo(700 * ROW_HEIGHT);
  expect(listed()).toEqual([]);
  expect(document.querySelectorAll(".sound-row[aria-busy=true]").length).toBeGreaterThan(5);
  deliver();
  await waitFor(() => {
    expect(listed()).toContain("Kick 700.wav");
  });
  expect(document.querySelectorAll(".sound-row[aria-busy=true]")).toHaveLength(0);
  expect(soundRequests()).toHaveLength(2);
});

test("an index that changed while scrolling starts the list again", async () => {
  shelfBecomes(indexedShelf({ [DRUMS]: many("Old", 1200) }));
  await renderApp();
  await openSounds();
  shelfBecomes(indexedShelf({ [DRUMS]: many("New", 1200) }));
  await scrollTo(400 * ROW_HEIGHT);
  await waitFor(() => {
    expect(listed()).toContain("New 400.wav");
  });
  expect(document.querySelector(".sound-list")?.textContent).not.toContain("Old");
});

test("other words are shown from their first row", async () => {
  shelfBecomes(indexedShelf({ [DRUMS]: many("Kick", 1200) }));
  await renderApp();
  await openSounds();
  await scrollTo(300 * ROW_HEIGHT);
  await typeWords("kick");
  expect(screen.getByRole("listbox", { name: "見つけた音" }).scrollTop).toBe(0);
  expect(listed()).toContain("Kick 0.wav");
});

test("a scan is a job next to the others: it can be stopped, and searching goes on", async () => {
  await renderApp();
  await openSounds();
  answering({ started: job().id });
  await press("調べ直す");
  answering(soundApp);
  tellScan(job());
  expect(await button("調べ直す")).toHaveProperty("disabled", true);
  expect(await button("フォルダを足す…")).toHaveProperty("disabled", true);
  expect(await button("Drums を、探すフォルダから外す")).toHaveProperty("disabled", false);
  expect(panel()?.textContent).toContain("いま並んでいるのは、前に調べたときのものです");
  await typeWords("snare");
  expect(listed()).toEqual(["Snare.wav"]);
  await press("やめる");
  await settled();
  const sent = vi.mocked(api.execute).mock.calls.map(([request]) => request);
  expect(sent.findLast((request) => !isRead(request))).toEqual({ op: "job_cancel", job: job().id });
  tellScan(null);
  endJob(job().id, { op: "sound_scan" }, { kind: "cancelled", message: "stopped" });
  await settled();
  expect(panel()?.textContent).toContain("やめました");
  expect(await button("調べ直す")).toHaveProperty("disabled", false);
});

test("a scan that goes on after the panel was closed can still be stopped from the bar below", async () => {
  await renderApp();
  await openSounds();
  // この画面が頼んだものではない (CLI からの) 確認でも、同じ。
  tellScan(job());
  expect(await button("調べ直す")).toHaveProperty("disabled", true);
  expect(document.querySelectorAll(".job")).toHaveLength(1);
  await press("音を探す欄を閉じる");
  expect(document.querySelector(".status .job")?.textContent).toContain("音のフォルダの確認");
});

test("while a file is being imported, the search goes on", async () => {
  await renderApp();
  await openSounds();
  tellJob(job({ kind: "import" }));
  await typeWords("kick");
  expect(listed()).toEqual(["Kick.wav"]);
  expect(document.querySelector(".status .job")?.textContent).toContain("音声ファイルの取り込み");
});

test("a search that is no longer wanted is cancelled by its name, and the line below stays with the last words", async () => {
  await renderApp();
  await openSounds();
  const { id } = job({ kind: "sounds" });
  answering({ started: id });
  await typeWords("sn");
  answering(soundApp);
  await typeWords("kick");
  expect(vi.mocked(api.execute).mock.calls.at(-1)?.[0]).toEqual({ op: "job_cancel", job: id });
  const before = line();
  endJob(id, { op: "sound_search", words: "sn" }, { kind: "cancelled", message: "stopped" });
  expect(line()).toBe(before);
  await settled();
  expect(line()).toContain(" kick");
  expect(document.querySelector(".status .result")?.textContent).toBe("ok");
  expect(listed()).toEqual(["Kick.wav"]);
});
