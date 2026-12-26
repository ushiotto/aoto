// 続けて押したプリセットの、待っている列: 答えの返らないアプリで止まらない、窓を閉じる前に待つ、結果は押した欄に出る。
import { act, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { answering, askToClose, endJob, requests, tellJob } from "./appHarness";
import { settled } from "./chainHarness";
import { present } from "./present";
import { click, jobOf, loads, openChainPresets, openLibrary, panel, slowly } from "./presetScene";

vi.mock(import("../api"));

afterEach(() => {
  vi.useRealTimers();
});

const footer = () => document.querySelector("footer")?.textContent;
const closing = (name: string) => screen.findByRole("alertdialog", { name });
const quits = () => requests().filter(({ op }) => op === "quit");

/** これから `show` に答えない。戻り値を呼ぶと、また答える。 */
function hangReads() {
  const original = present(vi.mocked(api.execute).getMockImplementation());
  vi.mocked(api.execute).mockImplementation(() => new Promise(() => {}));
  return () => {
    vi.mocked(api.execute).mockImplementation(original);
  };
}

/** Bass を当てる仕事が進んでいて、Acid がうしろで待っている。 */
async function twoLoads() {
  await openLibrary();
  await openChainPresets();
  const job = jobOf("preset");
  answering(slowly("Bass", job));
  await click("Bass を当てる");
  tellJob(job);
  await click("aoto の Acid を当てる");
  return job.id;
}

const LOADED = { folder: "/x", done: { did: "loaded", name: "Bass", key_left_out: false } } as const;

test("a load whose check before it has no answer gives up in time, sends nothing, and lets the next one go", async () => {
  await openLibrary();
  await openChainPresets();
  vi.useFakeTimers();
  const answer = hangReads();
  await click("Bass を当てる");
  await click("aoto の Acid を当てる");
  await act(() => vi.advanceTimersByTimeAsync(4000));
  expect(panel().queryByRole("alert")).toBeNull();
  answer();
  await act(() => vi.advanceTimersByTimeAsync(2000));
  await settled();
  expect(panel().getByRole("alert").textContent).toContain("答えがありません");
  expect(loads().map(({ name }) => name)).toEqual(["factory:Acid"]);
});

test("closing waits for the loads in the row, and counts them", async () => {
  const id = await twoLoads();
  askToClose();
  const waiting = await closing("閉じる前に、送った操作が終わるのを待っています");
  expect(within(waiting).getByText(/残り 2 件/u)).toBeDefined();
  await settled();
  expect(quits()).toEqual([]);
  endJob(id, present(loads()[0]), { presets: LOADED, revision: 1 });
  await vi.waitFor(() => {
    expect(quits()).toHaveLength(1);
  });
  expect(loads()).toHaveLength(2);
});

test("a load that did not go through while closing keeps the window open and is counted", async () => {
  const id = await twoLoads();
  askToClose();
  await closing("閉じる前に、送った操作が終わるのを待っています");
  answering({ kind: "rejected", message: "no" });
  endJob(id, present(loads()[0]), { kind: "cancelled", message: "the chain was changed" });
  const lost = await closing("通らなかった操作があるので、閉じていません");
  expect(within(lost).getByText(/2 件は断られました/u)).toBeDefined();
  expect(quits()).toEqual([]);
});

test("a result is said in the panel where it was asked for, not in the one that is open now", async () => {
  const id = await twoLoads();
  await click("プリセットの欄を閉じる");
  await openChainPresets("Room");
  endJob(id, present(loads()[0]), { presets: LOADED, revision: 1 });
  await settled();
  expect(loads()).toHaveLength(2);
  expect(panel().queryByRole("status")).toBeNull();
  expect(footer()).toContain("preset-load");
});

test("what is being loaded and how many wait is said, and the next result does not hide what the last one took away", async () => {
  const id = await twoLoads();
  expect(panel().getByRole("status").textContent).toContain("「Bass」を当てています (あと 1 件)");
  const done = { ...LOADED.done, envelopes_removed: 3 };
  endJob(id, present(loads()[0]), { presets: { folder: "/x", done }, revision: 1 });
  await settled();
  const said = panel().getByRole("status").textContent;
  expect(said).toContain("エンベロープが 3 本");
  expect(said).toContain("「Acid」を当てました");
  expect(said).not.toContain("当てています");
  // 終わってから押したものは、新しいひとまとまり。
  await click("aoto の Acid を当てる");
  expect(panel().getByRole("status").textContent).not.toContain("3 本");
});

test("a load that stopped stays said while the ones after it go on", async () => {
  const id = await twoLoads();
  endJob(id, present(loads()[0]), { kind: "cancelled", message: "the chain was changed" });
  await settled();
  expect(panel().getByRole("alert").textContent).toContain("the chain was changed");
  expect(panel().getByRole("status").textContent).toContain("「Acid」を当てました");
});

test("a load that changes nothing says so, because there is no step to undo", async () => {
  await openLibrary();
  await openChainPresets();
  answering({ presets: LOADED });
  await click("Bass を当てる");
  expect(panel().getByRole("status").textContent).toContain("何も変わっていません");
});
