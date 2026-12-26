// 入力を聞く (モニター): トラックの欄は保存する設定だけを変え、マイクを開く依頼は、帯のボタンを押したときだけ送る。
import { fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { MonitorState } from "../types";
import { audioBecomes, DOC, external, live, NEXT_DOC, renderApp, requests, sent, serve, tellAudio } from "./appHarness";
import { settled } from "./chainHarness";
import { audioReport, audioStatus, monitoring, view } from "./fixtures";
import { monitored } from "./recordingScene";
import { present } from "./present";

vi.mock(import("../api"));

const bar = () => screen.queryByRole("region", { name: "入力を聞く" });
const press = async (name: string) => {
  fireEvent.click(screen.getByRole("button", { name }), { detail: 1 });
  await settled();
};
let serial = 10;
const tell = async (state: MonitorState, latency: number | null = null) => {
  serial += 1;
  tellAudio(audioStatus({ serial, monitoring: monitoring(state, { latency_ms: latency }) }));
  await settled();
};

beforeEach(() => {
  serve(view({ project: monitored("in") }));
});

test("only an audio track has the choice, and choosing changes the song but opens nothing", async () => {
  serve(view({ project: monitored("off") }));
  await renderApp();
  expect(screen.queryByRole("combobox", { name: "Bass で入力の音を聞く" })).toBeNull();
  expect(bar()).toBeNull();
  const choice = screen.getByRole("combobox", { name: "Voice で入力の音を聞く" });
  fireEvent.change(choice, { target: { value: "auto" } });
  await settled();
  expect(sent()).toEqual({ type: "track_set_monitor", track: { id: 12 }, monitor: "auto" });
  expect(requests().map(({ op }) => op)).toEqual(["dispatch"]);
  expect(await screen.findByText(live("track-set-monitor id:12 auto"))).toBeDefined();
});

test("opening a song that wants to hear the input asks for nothing until the button is pressed", async () => {
  await renderApp();
  await settled();
  expect(requests()).toEqual([]);
  expect(present(bar()).textContent).toContain("ヘッドホン");
  await press("入力を聞く");
  expect(requests()).toEqual([{ op: "monitor_listen", listening: true, turn: 0, expected_document: DOC }]);
});

test("the bar shows what the app says, and the button stops it", async () => {
  await renderApp();
  await tell({ state: "opening" });
  expect(within(present(bar())).getByRole("status").textContent).toContain("入力を開いています");
  await tell({ state: "on" }, 21);
  expect(present(bar()).textContent).toContain("遅れ 21 ms");
  // 動き続ける数は、読み上げる場所の外。
  expect(within(present(bar())).getByRole("status").textContent).not.toContain("21 ms");
  await press("聞くのをやめる");
  expect(requests()).toEqual([{ op: "monitor_listen", listening: false, expected_document: DOC }]);
  // 押しただけでは、まだ聞いている: 替わるのは、アプリがそう言ってから。
  expect(present(bar()).textContent).toContain("入力を聞いています");
  await tell({ state: "off" });
  expect(present(bar()).textContent).toContain("入力は聞いていません");
});

test("a lost input says so and can be asked for again", async () => {
  await renderApp();
  await tell({ state: "failed", refusal: { reason: "input_lost", message: "raw" } });
  expect(present(bar()).textContent).toContain("つなぎ直して");
  await press("入力を聞く");
  expect(requests()).toHaveLength(1);
});

test("the ask is for the document on the screen", async () => {
  await renderApp();
  external({ document: NEXT_DOC, project: monitored("in") }, { op: "show" });
  audioBecomes(audioReport(audioStatus({ serial: 99 })));
  await settled();
  await press("入力を聞く");
  expect(requests()).toEqual([{ op: "monitor_listen", listening: true, turn: 0, expected_document: NEXT_DOC }]);
});
