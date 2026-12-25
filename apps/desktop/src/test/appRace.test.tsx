// レビュー (#86): 画面と CLI が同時に動かすときの、押した操作の行く末。押したときに見ていた表示を前提に送ること、
// 続けて押した相対的な操作が積み重なること、送らなかった操作を知らせること、答えが返らない依頼で止まらないこと。
import { act, fireEvent, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import {
  answering,
  applying,
  expectedRevisions,
  external,
  holdNextAnswer,
  NEXT_DOC,
  reads,
  renderApp,
  requests,
  seen,
  serve,
} from "./appHarness";
import { project, view } from "./fixtures";

vi.mock(import("../api"));

beforeEach(() => {
  serve();
  answering(applying());
});

afterEach(() => {
  vi.useRealTimers();
});

const tempo = (bpm: number) => project({ tempo: bpm });
const faster = () => screen.getByRole("button", { name: "テンポを上げる" });
const status = () => screen.getByRole("contentinfo").textContent;
const tempoSet = (bpm: number) => ({ type: "tempo_set", bpm });
const settled = () => vi.mocked(api.execute).mock.settledResults.length;

test("three quick steps add up: each one starts from the value the one before it produces", async () => {
  await renderApp();
  const deliver = holdNextAnswer();
  // 応答を待たずに 3 回押す (画面は、まだ 120 と revision 0 を描いている)。
  fireEvent.click(faster());
  fireEvent.click(faster());
  fireEvent.click(faster());
  await vi.waitFor(() => {
    expect(requests()).toHaveLength(1);
  });
  deliver();
  expect(await screen.findByText("123.00")).toBeDefined();
  expect(requests()).toMatchObject([
    { command: tempoSet(121) },
    { command: tempoSet(122) },
    { command: tempoSet(123) },
  ]);
  // 自分の依頼どうしで「古い」と断られない: 前の応答の revision を、次の前提にする。
  expect(expectedRevisions()).toEqual([0, 1, 2]);
  expect(reads()).toBe(1);
});

test("a step pressed right after Undo starts from what the undo brings back", async () => {
  serve(view({ project: tempo(130), revision: 5 }));
  answering(applying(tempo(100)));
  const user = await renderApp();
  const deliver = holdNextAnswer();
  await user.click(screen.getByRole("button", { name: "Undo" }));
  // Undo の答えを待たずに ＋。画面は、まだ 130 を描いている。
  fireEvent.click(faster());
  deliver();
  expect(await screen.findByText("101.00")).toBeDefined();
  expect(requests().at(-1)).toMatchObject({ command: tempoSet(101), ...seen(6) });
});

test("an action pressed on a newer view from the CLI is sent with what that view showed", async () => {
  const user = await renderApp();
  const deliver = holdNextAnswer();
  await user.click(faster());
  await vi.waitFor(() => {
    expect(requests()).toHaveLength(1);
  });
  // 自分の依頼 (revision 1) の答えが届く前に、CLI がテンポを 140 にし (revision 2)、その表示が先に描かれる。
  external({ project: tempo(140), revision: 2 }, { op: "dispatch", command: { type: "tempo_set", bpm: 140 } });
  expect(await screen.findByText("140.00")).toBeDefined();
  // 140 を見て押した ＋ は、140 の表示 (revision 2) を前提に 141 を送る。前の自分の答え (revision 1) を前提にしない。
  await user.click(faster());
  deliver();
  expect(await screen.findByText("141.00")).toBeDefined();
  expect(requests().at(-1)).toMatchObject({ command: tempoSet(141), ...seen(2) });
  expect(status()).not.toContain("読み直しました");
  expect(reads()).toBe(1);
});

test("an action pressed on the document the CLI switched to is sent to that document", async () => {
  const user = await renderApp();
  const deliver = holdNextAnswer();
  await user.click(faster());
  await vi.waitFor(() => {
    expect(requests()).toHaveLength(1);
  });
  external({ document: NEXT_DOC, project: project({ tempo: 90, tracks: [] }), revision: 0 }, { op: "new" });
  expect(await screen.findByText("90.00")).toBeDefined();
  // 新しい文書を見て押した ＋ は、前の文書への依頼の続きではない。新しい文書を前提に送る。
  await user.click(faster());
  deliver();
  expect(await screen.findByText("91.00")).toBeDefined();
  expect(requests().at(-1)).toMatchObject({ command: tempoSet(91), ...seen(0, NEXT_DOC) });
});

test("after a stale answer the status line says how many queued actions were not sent, a save included", async () => {
  serve(view({ path: "/Users/me/song.aoto" }));
  answering(applying());
  const user = await renderApp();
  // CLI がテンポを 140 にした (revision 1)。通知は、まだ画面に届いていない。
  external({ project: tempo(140), revision: 1 }, { op: "show" }, false);
  const deliver = holdNextAnswer();
  fireEvent.click(faster());
  fireEvent.click(faster());
  await user.keyboard("{Meta>}s{/Meta}");
  // 保存は、送る前に、いまの状態を読む (起動時と合わせて 2 回め)。
  await vi.waitFor(() => {
    expect(reads()).toBe(2);
  });
  deliver();
  expect(await screen.findByText(/実行せずに読み直しました: revision is 1/u)).toBeDefined();
  // 断られた 1 つのあとに待っていた ＋ と保存は、送らない。読み直しは 1 回。
  expect(status()).toContain("待っていた操作 2 件は送っていません");
  expect(await screen.findByText("140.00")).toBeDefined();
  expect(requests()).toHaveLength(1);
  expect(reads()).toBe(3);
});

test("a step made after a save is queued starts another gesture, although the save has not answered yet", async () => {
  serve(view({ path: "/Users/me/song.aoto" }));
  answering(applying());
  const user = await renderApp();
  await user.click(faster());
  expect(await screen.findByText("121.00")).toBeDefined();
  expect(requests().at(-1)).toMatchObject({ gesture: "tempo:0" });

  const deliver = holdNextAnswer();
  await user.keyboard("{Meta>}s{/Meta}");
  await vi.waitFor(() => {
    expect(requests().at(-1)).toMatchObject({ op: "save" });
  });
  // 保存の答えを待たずに、すぐ ＋ (800 ms 以内)。保存の前のジェスチャーの続きにしない。
  fireEvent.click(faster());
  deliver();
  expect(await screen.findByText("122.00")).toBeDefined();
  expect(requests().at(-1)).toMatchObject({ command: tempoSet(122), gesture: "tempo:1" });
});

test("a request that never answers shows that it waits, then is given up without sending it again", async () => {
  const user = await renderApp();
  // この依頼の答えは、いつまでも返らない。
  vi.mocked(api.execute).mockImplementationOnce(() => new Promise(() => {}));
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  fireEvent.click(faster());
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await act(() => vi.advanceTimersByTimeAsync(1000));
  expect(status()).toContain("応答待ち");
  expect(status()).toContain("tempo-set 121");

  await act(() => vi.advanceTimersByTimeAsync(60_000));
  vi.useRealTimers();
  // 実行されたか分からない。読み直すだけで、送り直さない。待っていた Undo も送らない。
  expect(await screen.findByText(/実行されたか分かりません/u)).toBeDefined();
  expect(status()).toContain("待っていた操作 1 件は送っていません");
  expect(requests()).toHaveLength(1);
  await vi.waitFor(() => {
    expect(reads()).toBe(2);
  });
  // 次の操作は、止まらずに送られる。
  await user.click(faster());
  await vi.waitFor(() => {
    expect(requests().at(-1)).toMatchObject({ command: tempoSet(121), ...seen(0) });
  });
  expect(settled()).toBeGreaterThan(0);
});
