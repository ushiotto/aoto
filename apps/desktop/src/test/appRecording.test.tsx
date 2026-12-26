// 録音の画面: 始める・終える、進みと結果、断り。録っているあいだに、ほかのことが起きても、録音の出し方は、アプリの言うとおり。
import { fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import type { Meter, RecordState } from "../types";
import { answering, lastRequest, live, renderApp, requests, seen, sent, serve, tellMeters } from "./appHarness";
import { settled } from "./chainHarness";
import { view } from "./fixtures";
import { recordingBecomes } from "./recordingHarness";
import { openEmptySlot, recording, studio, TAKE } from "./recordingScene";

vi.mock(import("../api"));

const bar = () => screen.queryByRole("region", { name: "録音" });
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

test("an audio track has an R of its own, which MIDI cannot switch because the app refuses it", async () => {
  await renderApp();
  const arm = button("Voice の録音の対象");
  expect(arm.getAttribute("aria-pressed")).toBe("true");
  expect(Object.hasOwn(arm.dataset, "map")).toBe(false);
  expect(Object.hasOwn(button("Bass の録音と MIDI の対象").dataset, "map")).toBe(true);
  await press("Voice の録音の対象");
  expect(sent()).toEqual({ type: "track_set_arm", track: { id: 12 }, armed: false });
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
    // 書けた長さは、段階が進んでも戻らない。
    expect(bar()?.textContent).toContain("2.0 秒");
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
  const meter = screen.getByRole("meter", { name: "録音の入力の大きさ" });
  // モノラルの入力は、棒 1 本。
  expect(meter.children).toHaveLength(1);
  expect(meter.querySelector(".meter-peak")).toHaveProperty("style.width", "0%");
  const loud: Meter = { peak_db: [0, null], rms_db: [-6, null], samples_over_0db: 0, samples_not_finite: 0 };
  const silent: Meter = { ...loud, peak_db: [null, null], rms_db: [null, null] };
  await tellMeters({ tracks: [], master: silent, reductions: [], input: loud });
  expect(meter.querySelector(".meter-peak")).toHaveProperty("style.width", "91%");
  expect(meter.getAttribute("aria-valuetext")).toBe("ピーク 0 dB");
  // 入力が閉じたら、値は届かない。最後の値を出し続けない。
  await tellMeters({ tracks: [], master: silent, reductions: [] });
  expect(meter.querySelector(".meter-peak")).toHaveProperty("style.width", "0%");
  recordingBecomes({ recording: recording({ take: "00000000000000d1.1", channels: 2 }) });
  expect(screen.getByRole("meter", { name: "録音の入力の大きさ" }).children).toHaveLength(2);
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

test("a refused start says what to do, and only at the slot it was for", async () => {
  await renderApp();
  await openEmptySlot();
  answering({ kind: "not_armed", message: "track 2 is not armed" });
  await press("録音");
  expect(screen.getByRole("alert").textContent).toContain("「録音の対象にする」(R) を押してから");
  answering({ kind: "audio", message: "there is no input" });
  await press("録音");
  expect(screen.getByRole("alert").textContent).toContain("音声の設定の Input");
  fireEvent.click(button("Voice シーン1 空"), { detail: 1 });
  fireEvent.doubleClick(button("Voice シーン1 空"), { detail: 2 });
  await settled();
  expect(screen.getByText("Voice › シーン 1")).toBeDefined();
  expect(screen.queryByRole("alert")).toBeNull();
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
  expect(lastRequest()).toMatchObject({ op: "record_stop", take: TAKE });
});

test("a screen that could not subscribe still learns of the recording from the answers", async () => {
  vi.mocked(api.onRecordingChanged).mockRejectedValue(new Error("no"));
  await renderApp();
  recordingBecomes({ recording: recording() }, { notify: false });
  fireEvent.click(button("テンポを上げる"));
  await settled();
  expect(bar()?.textContent).toContain("録音中");
});
