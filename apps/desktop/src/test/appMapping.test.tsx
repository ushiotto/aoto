// 音声の設定の欄の、MIDI の割り当て: 部品を選び、つまみを動かして覚えさせ、一覧から範囲を変える・消す。
import { act, fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { mappables, MAPPED_OPERATIONS } from "../logic/mapTargets";
import type { Mapping, MidiStatus } from "../types";
import { answering, DOC, external, live, renderApp, requests, seen, serve } from "./appHarness";
import { audioStatus, bus, clip, project, track, view } from "./fixtures";
import { midiStatus } from "./midiFixtures";

vi.mock(import("../api"));

const SEND = { to: 20, level_db: -6, pre: false };
const SONG = project({
  tracks: [track({ clips: [clip({ name: "Riff" }), null], sends: [SEND] }), bus("return")],
});
const PAN: Mapping = {
  id: 90,
  source: { input: "101", channel: 1, control: { cc: 10 } },
  target: { type: "track_mix", track: 10, param: "pan" },
  range: { from: -1, to: 1 },
};
const PAD: Mapping = {
  id: 91,
  source: { input: "101", channel: 1, control: { cc: 10 } },
  target: { type: "clip_launch", track: 10, scene: 1 },
  range: null,
};

/** アプリ役: 覚えさせる依頼に、待っている先を付けて答える。 */
function learns() {
  let serial = 10;
  let started = 0;
  answering((request) => {
    if (request.op !== "midi_learn") return {};
    serial += 1;
    if (request.target !== null) started += 1;
    const learning = request.target === null ? null : ({ type: "track_mix", track: 10, param: "pan" } as const);
    return { audio: { status: audioStatus(), midi: midiStatus({ serial, learning, learns: started }) } };
  });
}

beforeEach(() => {
  serve(view({ project: SONG }));
  learns();
});

function tellMidi(status: MidiStatus) {
  act(() => vi.mocked(api.onMidiChanged).mock.lastCall?.[0](status));
}

async function openMap() {
  const user = await renderApp();
  await user.click(await screen.findByRole("button", { name: "音声の設定" }));
  await user.click(screen.getByRole("button", { name: "Map" }));
  const panel = within(screen.getByRole("region", { name: "MIDI の割り当て" }));
  const learn = panel.getByRole("button", { name: "割り当てる" });
  await vi.waitFor(() => {
    expect(panel.queryByText("読み込み中…")).toBeNull();
  });
  return { user, panel, learn };
}

const learned = (target: unknown) => ({ op: "midi_learn", target, expected_document: DOC });
/** `only` 番の待ちを、やめる依頼。 */
const stopped = (only: number) => ({ op: "midi_learn", target: null, only, expected_document: DOC });
/** 選ばれた先の種類。ほかの依頼が混じっていれば、その名前。 */
const chosen = () => requests().map((request) => (request.op === "midi_learn" ? request.target?.type : request.op));
/** 画面の部品が名乗る先: その種類と、その部品の操作 (ボタンのときだけ)。 */
const named = () =>
  Array.from(document.querySelectorAll<HTMLElement>("[data-map]")).map(({ dataset }) => ({
    name: dataset["map"] ?? "",
    kind: mappables(SONG).get(dataset["map"] ?? "")?.target.type,
    operation: dataset["operation"],
  }));
const PAN_TARGET = { type: "track_mix", track: { id: 10 }, param: "pan" };

test("choosing a control asks to learn it instead of using it, and Escape leaves", async () => {
  const { user, panel, learn } = await openMap();
  await user.click(learn);
  expect(learn.getAttribute("aria-pressed")).toBe("true");
  expect(panel.getByRole("status").textContent).toBe("割り当てる部品を押してください");
  await user.click(screen.getByRole("button", { name: "Bass のパンを上げる" }));
  expect(requests()).toEqual([learned(PAN_TARGET)]);
  expect(await panel.findByText(/01 Bass · パン: つまみかパッドを動かして/u)).toBeDefined();
  expect(screen.getByText(`$ aoto --live midi-learn track_mix/id:10/pan --expected-document ${DOC}`)).toBeDefined();
  await user.keyboard("{Escape}");
  expect(requests().at(-1)).toEqual(stopped(1));
  expect(learn.getAttribute("aria-pressed")).toBe("false");
  // 終えたら、部品はいつもどおり。欄は開いたまま。
  await user.click(screen.getByRole("button", { name: "Bass のミュート" }));
  expect(requests().at(-1)).toMatchObject({ op: "dispatch", command: { type: "track_set_mute" } });
  // もう 1 度の Escape で、欄が閉じる。
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("region", { name: "音声の設定" })).toBeNull();
});

test("no press of a chosen control reaches it, by pointer or by keyboard", async () => {
  const { user, learn } = await openMap();
  await user.click(learn);
  await user.dblClick(screen.getByRole("button", { name: "Bass シーン2 空" }));
  await user.click(screen.getByRole("button", { name: "再生" }));
  screen.getByRole("button", { name: /^Drop/u }).focus();
  await user.keyboard("{Enter}");
  const select = screen.getByRole("combobox", { name: "Bass のフィルター" });
  // 選択欄は、押しはじめを止めないと、一覧が開いてしまう。
  expect(fireEvent.mouseDown(select)).toBe(false);
  expect(fireEvent.pointerDown(select)).toBe(false);
  await user.click(select);
  expect(chosen()).toEqual(["clip_launch", "clip_launch", "transport_start", "scene_launch", "device_param"]);
});

test("what cannot be mapped works as always, so that a dial can be reached", async () => {
  const { user, learn } = await openMap();
  await user.click(learn);
  await user.click(screen.getByRole("button", { name: "Bass のデバイスチェーン" }));
  expect(requests()).toEqual([]);
  await user.click(screen.getByRole("button", { name: /^Bass 4 \S+$/u }));
  const dial = screen.getByRole("slider", { name: /Bass .*Cutoff/u });
  await user.click(dial);
  expect(requests()).toEqual([
    learned({ type: "device_param", track: { id: 10 }, device: { id: 1004 }, param: "cutoff_hz" }),
  ]);
});

test("a control without a part on the screen is chosen by name", async () => {
  const { user, panel, learn } = await openMap();
  await user.click(learn);
  await user.selectOptions(panel.getByRole("combobox"), "再生・停止の切り替え");
  expect(requests()).toEqual([learned({ type: "play_stop" })]);
});

test("leaving the face while waiting stops the waiting, and nothing is sent when nothing waits", async () => {
  const { user, learn } = await openMap();
  await user.click(learn);
  await user.click(screen.getByRole("button", { name: "再生" }));
  await user.click(screen.getByRole("button", { name: "Audio" }));
  await vi.waitFor(() => {
    expect(requests()).toEqual([learned({ type: "transport_start" }), stopped(1)]);
  });
  expect(document.body.classList.contains("mapping")).toBe(false);
  await user.click(screen.getByRole("button", { name: "Map" }));
  await user.click(screen.getByRole("button", { name: "割り当てる" }));
  await user.click(screen.getByRole("button", { name: "Audio" }));
  expect(requests()).toHaveLength(2);
});

test("a wait started by the CLI is shown and can be stopped, and closing the panel leaves it alone", async () => {
  const { user, panel, learn } = await openMap();
  tellMidi(midiStatus({ serial: 5, learning: { type: "master_volume" }, learns: 4 }));
  expect(panel.getByText(/マスターの音量: つまみ/u)).toBeDefined();
  await user.click(screen.getByRole("button", { name: "Audio" }));
  expect(requests()).toEqual([]);
  await user.click(screen.getByRole("button", { name: "Map" }));
  tellMidi(midiStatus({ serial: 6, learning: { type: "master_volume" }, learns: 5 }));
  await user.click(screen.getByRole("button", { name: "割り当てる" }));
  expect(requests()).toEqual([stopped(5)]);
  expect(learn.isConnected).toBe(false);
});

test("the list shows the range, what shares a control and what waits, and each change is one request", async () => {
  const { user, panel } = await openMap();
  expect(panel.getByText("割り当てはまだありません")).toBeDefined();
  act(() => {
    external({ project: { ...SONG, mappings: [PAN, PAD] }, revision: 3 }, { op: "show" });
  });
  tellMidi(midiStatus({ serial: 7, waiting: [90] }));
  const rows = panel.getAllByRole("listitem");
  expect(rows).toHaveLength(2);
  expect(rows[0]?.textContent).toContain("ch1 CC10 · Keys → 01 Bass · パン");
  expect(rows.map((row) => row.textContent.includes("共有 1"))).toEqual([true, true]);
  expect(rows.map((row) => row.textContent.includes("待ち"))).toEqual([true, false]);
  const from = panel.getByRole("textbox", { name: /左端の値/u });
  await user.clear(from);
  await user.type(from, "-0.5{Enter}");
  const typed = { type: "mapping_set_range", mapping: { id: 90 }, from: -0.5, to: 1 } as const;
  expect(requests()).toEqual([{ op: "dispatch", command: typed, ...seen(3) }]);
  expect(
    await screen.findByText(live("mapping-set-range id:90", 3).replace(/ --.*$/u, ""), { exact: false }),
  ).toBeDefined();
  await user.click(panel.getByRole("button", { name: /向きを逆に/u }));
  expect(requests().at(-1)).toMatchObject({ command: { type: "mapping_set_range", from: 1, to: -1 } });
  await user.click(panel.getByRole("button", { name: /Riff|Intro.*割り当てを消す/u }));
  expect(requests().at(-1)).toMatchObject({ command: { type: "mapping_remove", mapping: { id: 91 } } });
});

test("a range that is not a number goes back, and is not sent", async () => {
  serve(view({ project: { ...SONG, mappings: [PAN] } }));
  const { user, panel } = await openMap();
  const to = panel.getByRole<HTMLInputElement>("textbox", { name: /右端の値/u });
  await user.clear(to);
  await user.type(to, "wide{Enter}");
  expect(to.value).toBe("1");
  expect(requests()).toEqual([]);
});

test("closing the panel never stops what another client started to learn meanwhile", async () => {
  const { user, learn } = await openMap();
  await user.click(learn);
  await user.click(screen.getByRole("button", { name: "再生" }));
  await vi.waitFor(() => {
    expect(requests()).toEqual([learned({ type: "transport_start" })]);
  });
  // CLI が、別の先を待ち始めた。
  tellMidi(midiStatus({ serial: 50, learning: { type: "master_volume" }, learns: 2 }));
  await user.click(screen.getByRole("button", { name: "Audio" }));
  // 待ちは続いているので、押したものは、その待ちの先になる (やめる依頼は送っていない)。
  // 依頼は 1 列で送るので、あとから送ったものが届いたときには、やめる依頼も (あれば) 届いている。
  await user.click(screen.getByRole("button", { name: "Bass のミュート" }));
  await vi.waitFor(() => {
    expect(requests()).toMatchObject([{ op: "midi_learn" }, { op: "midi_learn", target: { type: "track_mute" } }]);
  });
});

test("every part that says it can be mapped names a target of the project and the operation it does", async () => {
  const { user } = await openMap();
  await user.click(screen.getByRole("button", { name: "Bass のデバイスチェーン" }));
  const chain = named();
  await user.click(screen.getByRole("button", { name: /^Bass の行き先/u }));
  const parts = [...chain, ...named()];
  expect(parts.filter(({ kind }) => kind === undefined)).toEqual([]);
  const operations = new Map<string | undefined, string>(Object.entries(MAPPED_OPERATIONS));
  const buttons = parts.filter(({ operation }) => operation !== undefined);
  expect(buttons.filter(({ kind, operation }) => operations.get(kind) !== operation)).toEqual([]);
  const kinds = new Set<string | undefined>(parts.map(({ kind }) => kind));
  // 部品のないものは、名前で選ぶ (unseenTargets)。
  const missing = Object.keys(MAPPED_OPERATIONS).filter((kind) => !kinds.has(kind));
  expect(missing.toSorted()).toEqual(["play_stop", "track_stop"]);
});
