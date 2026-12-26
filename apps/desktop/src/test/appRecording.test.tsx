// 録音の画面: 始める・終える、進みと結果、断り。録っているあいだに、ほかのことが起きても、録音の出し方は、アプリの言うとおり。
import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import type { Meter, RecordState } from "../types";
import {
  answering,
  askToClose,
  DOC,
  external,
  holdNextAnswer,
  lastRequest,
  live,
  NEXT_DOC,
  renderApp,
  requests,
  seen,
  sent,
  serve,
  strictly,
  tellMeters,
} from "./appHarness";
import { settled } from "./chainHarness";
import { view } from "./fixtures";
import { recordingBecomes, tellRecording } from "./recordingHarness";
import { filled, openEmptySlot, recording, studio, takeResult } from "./recordingScene";

vi.mock(import("../api"));

const bar = () => screen.queryByRole("region", { name: "録音" });
const result = () => screen.queryByRole("region", { name: "録音の結果" });
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const START = { op: "record_start", slot: { track: { id: 12 }, scene: { id: 2 } } } as const;
const press = async (name: string) => {
  fireEvent.click(button(name), { detail: 1 });
  await settled();
};

beforeEach(() => {
  serve(view({ project: studio() }));
});

test("an armed empty slot starts a recording, with what was seen and the same CLI line", async () => {
  await renderApp();
  await openEmptySlot();
  await press("録音");
  expect(lastRequest()).toEqual({ ...START, ...seen(0) });
  expect(screen.getByText(live("record-start id:12 id:2"))).toBeDefined();
  // 録音していると言うのは、アプリだけ。通っただけでは、録音中とは出さない。
  expect(bar()).toBeNull();
});

test("a track that is not armed offers to arm it, and the second click of a double click does not record", async () => {
  await renderApp();
  await openEmptySlot(false);
  expect(screen.queryByRole("button", { name: "録音" })).toBeNull();
  answering(() => ({ project: studio(true), revision: 1 }));
  await press("録音の対象にする");
  expect(sent()).toEqual({ type: "track_set_arm", track: { id: 12 }, armed: true });
  fireEvent.click(button("録音"), { detail: 2 });
  await settled();
  expect(requests()).toHaveLength(1);
  await press("録音");
  expect(lastRequest()).toMatchObject(START);
});

test.each<[RecordState, string, boolean]>([
  ["opening", "入力を開いています", true],
  ["waiting", "録音待ち", true],
  ["recording", "録音中", true],
  ["finishing", "録り終えました", false],
  ["publishing", "録り終えました", false],
])(
  "%s is shown with its slot marked, and can be stopped while there is something to stop",
  async (state, title, can) => {
    await renderApp();
    recordingBecomes({ recording: recording({ state }) });
    expect(bar()?.textContent).toContain(title);
    expect(button("録音を終える")).toHaveProperty("disabled", !can);
    expect(button("Voice シーン2 録音中").className).toContain("recording");
    expect(button("Voice シーン1 空").className).not.toContain("recording");
  },
);

test("the time and the level come from the app, and a silent start is not taken for a missing input", async () => {
  await renderApp();
  recordingBecomes({ recording: recording({ frames: 48_000 }) });
  expect(bar()?.textContent).toContain("1.0 秒");
  recordingBecomes({ recording: recording({ frames: 96_000 }) });
  expect(bar()?.textContent).toContain("2.0 秒");
  const meter = screen.getByRole("figure", { name: "録音の入力の大きさ" });
  // モノラルの入力は、棒 1 本。
  expect(meter.children).toHaveLength(1);
  expect(meter.querySelector(".meter-peak")).toHaveProperty("style.width", "0%");
  const loud: Meter = { peak_db: [0, null], rms_db: [-6, null], samples_over_0db: 0, samples_not_finite: 0 };
  const silent: Meter = { ...loud, peak_db: [null, null], rms_db: [null, null] };
  await tellMeters({ tracks: [], master: silent, reductions: [], input: loud });
  expect(meter.querySelector(".meter-peak")).toHaveProperty("style.width", "91%");
  // 入力が閉じたら、値は届かない。最後の値を出し続けない。
  await tellMeters({ tracks: [], master: silent, reductions: [] });
  expect(meter.querySelector(".meter-peak")).toHaveProperty("style.width", "0%");
  recordingBecomes({ recording: recording({ take: "00000000000000d1.1", channels: 2 }) });
  expect(screen.getByRole("figure", { name: "録音の入力の大きさ" }).children).toHaveLength(2);
});

test("stop goes out by the document alone, even when an edit is still waiting for its answer", async () => {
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
  expect(lastRequest()).toEqual({ op: "record_stop", expected_document: DOC });
  // 終わったと言うのは、アプリ。
  expect(bar()).not.toBeNull();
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

test("a refusal to start is said at the slot, and goes away with the next try", async () => {
  await renderApp();
  await openEmptySlot();
  answering({ kind: "audio", message: "macOS does not let aoto use the microphone: allow aoto in System Settings" });
  await press("録音");
  expect(screen.getByRole("alert").textContent).toContain("allow aoto in System Settings");
  answering({});
  await press("録音");
  expect(screen.queryByRole("alert")).toBeNull();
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

test("while one recording runs, another cannot be started and its slot says so", async () => {
  await renderApp();
  await openEmptySlot();
  recordingBecomes({ recording: recording() });
  expect(button("録音")).toHaveProperty("disabled", true);
  expect(screen.getByText("ここに録音しています")).toBeDefined();
  recordingBecomes({ recording: recording({ take: "00000000000000d1.1", scene: 1 }) });
  expect(screen.queryByText("ここに録音しています")).toBeNull();
});

test("a recording started from the CLI is shown and can be stopped here, also when the screen opens in the middle", async () => {
  serve(view({ project: studio(), recording: recording() }));
  await renderApp();
  expect(bar()?.textContent).toContain("録音中");
  await press("録音を終える");
  expect(lastRequest()).toMatchObject({ op: "record_stop" });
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

test("a screen that could not subscribe still learns of the recording from the answers", async () => {
  vi.mocked(api.onRecordingChanged).mockRejectedValue(new Error("no"));
  await renderApp();
  recordingBecomes({ recording: recording() }, { notify: false });
  fireEvent.click(button("テンポを上げる"));
  await settled();
  expect(bar()?.textContent).toContain("録音中");
});
