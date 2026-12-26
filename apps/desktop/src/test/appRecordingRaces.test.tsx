// 録音の画面と、ほかのことの行き違い: 遅れた答え、録っているあいだの編集・Undo・別の文書・閉じる操作。録音の出し方は、いつもアプリの言うとおり。
import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import {
  answering,
  askToClose,
  DOC,
  external,
  holdNextAnswer,
  lastRequest,
  NEXT_DOC,
  renderApp,
  requests,
  serve,
  strictly,
} from "./appHarness";
import { settled } from "./chainHarness";
import { view } from "./fixtures";
import { recordingBecomes, tellRecording } from "./recordingHarness";
import { filled, openEmptySlot, recording, studio, TAKE, takeResult } from "./recordingScene";

vi.mock(import("../api"));

const bar = () => screen.queryByRole("region", { name: "録音" });
const result = () => screen.queryByRole("region", { name: "録音の結果" });
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const press = async (name: string) => {
  fireEvent.click(button(name), { detail: 1 });
  await settled();
};

beforeEach(() => {
  serve(view({ project: studio() }));
});

test("stop goes out by its take and document, even when an edit is still waiting for its answer", async () => {
  await renderApp();
  answering(strictly());
  recordingBecomes({ recording: recording() });
  const deliver = holdNextAnswer();
  fireEvent.click(button("テンポを上げる"));
  fireEvent.click(button("録音を終える"));
  await settled();
  expect(requests()).toHaveLength(1);
  answering({});
  act(deliver);
  await settled();
  expect(lastRequest()).toEqual({ op: "record_stop", take: TAKE, expected_document: DOC });
  // 終わったと言うのは、アプリ。
  expect(bar()).not.toBeNull();
});

test("a stop that waited while its recording ended and another began still names the one that was on screen", async () => {
  await renderApp();
  answering(strictly());
  recordingBecomes({ recording: recording() });
  const deliver = holdNextAnswer();
  fireEvent.click(button("テンポを上げる"));
  fireEvent.click(button("録音を終える"));
  await settled();
  recordingBecomes({ take: takeResult() });
  recordingBecomes({ recording: recording({ take: "00000000000000d1.1" }) });
  answering({});
  act(deliver);
  await settled();
  expect(lastRequest()).toMatchObject({ op: "record_stop", take: TAKE });
  expect(bar()?.textContent).toContain("録音中");
});

test("a stop that crosses the end of the recording is refused in words, and the result stays", async () => {
  await renderApp();
  recordingBecomes({ recording: recording() });
  answering({ kind: "not_recording", message: "nothing is being recorded" });
  await press("録音を終える");
  expect(screen.getByRole("contentinfo").textContent).toContain("録音していません");
  recordingBecomes({ take: takeResult() });
  expect(result()?.textContent).toContain("録音しました (2.0 秒)");
});

test("a slot that was filled between the look and the press starts nothing", async () => {
  await renderApp();
  await openEmptySlot();
  // CLI が埋めた。画面には、まだ届いていない。
  external({ project: filled() }, { op: "show" }, false);
  await press("録音");
  expect(requests()).toEqual([]);
  // 送る前に読んだので、いまは、そこにあるクリップが出ている。
  expect(screen.queryByRole("button", { name: "録音" })).toBeNull();
  expect(button("Voice シーン2 Clip 1")).toBeDefined();
});

test("a press meant for the document before starts nothing in the one that took its place", async () => {
  await renderApp();
  await openEmptySlot();
  external({ project: studio(), document: NEXT_DOC }, { op: "show" }, false);
  await press("録音");
  expect(requests()).toEqual([]);
});

test("undo, another document and closing while recording leave the recording to the app", async () => {
  await renderApp();
  recordingBecomes({ recording: recording() });
  // 録音先のトラックが、Undo で消えた。録音は続いていて、終えられる。
  act(() => {
    external({ project: { ...studio(), tracks: [] } }, { op: "dispatch", command: { type: "undo" } });
  });
  expect(bar()?.textContent).toContain("もう無いスロット");
  expect(button("録音を終える")).toHaveProperty("disabled", false);
  // 別の文書を開いた。同じ番号のスロットがあっても、そこに録っているとは出さない。
  act(() => {
    external({ project: studio(), document: NEXT_DOC }, { op: "new" });
  });
  expect(bar()?.textContent).toContain("前の文書のスロット");
  expect(button("Voice シーン2 空").className).not.toContain("recording");
  recordingBecomes({ take: takeResult({ fate: { state: "kept", why: "another project was opened" } }) });
  expect(result()?.textContent).toContain("テイクとして残しました");
  // 閉じる依頼は、録音のために変えない (アプリが、録れたところまでをテイクに残す)。
  recordingBecomes({ recording: recording({ document: NEXT_DOC }) });
  askToClose();
  await settled();
  expect(lastRequest()).toMatchObject({ op: "quit", discard: false });
});

test("notices and answers that cross leave the newest state, and a late one does not bring a recording back", async () => {
  await renderApp();
  const before = recordingBecomes({ recording: recording({ state: "opening", frames: 0 }) });
  const running = recordingBecomes({ recording: recording() });
  tellRecording(before);
  expect(bar()?.textContent).toContain("録音中");
  recordingBecomes({ take: takeResult() });
  tellRecording(running);
  expect(bar()).toBeNull();
  expect(result()).not.toBeNull();
});
