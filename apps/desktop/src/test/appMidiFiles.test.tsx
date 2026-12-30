// MIDI ファイル: 空のスロットに、ファイルのトラックを 1 つ選んで置く。開いているクリップと曲のノートを書き出す。
import { act, fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import type { Request, View } from "../types";
import { answering, external, live, NEXT_DOC, renderApp, requests, seen, serve } from "./appHarness";
import { carryFiles, carryTo, settled } from "./fileCarry";
import { clip, project, track, view } from "./fixtures";
import { LISTING, PLACED, WRITTEN } from "./midiFileHarness";
import { marks, slot } from "./moveHarness";
import { summaryOf } from "./summary";

vi.mock(import("../api"));

const PATH = "/tmp/break.mid";
const RIFF = clip({ id: 50, name: "Riff" });
const BASS = track({ id: 10, name: "Bass", clips: [RIFF, null] });
const LEAD = track({ id: 11, name: "Lead", clips: [null, null] });
const VOICE = track({ id: 12, name: "Voice", role: "audio", clips: [null, null] });
const SONG = project({ tracks: [BASS, LEAD, VOICE] });
const AT = { track: { id: 11 }, scene: { id: 1 } };

const button = (name: string | RegExp) => screen.getByRole("button", { name });
const press = async (name: string | RegExp) => {
  fireEvent.click(button(name));
  await settled();
};
const dialog = () => within(screen.getByRole("alertdialog"));
const escape = () => {
  fireEvent.keyDown(button("置く"), { key: "Escape" });
};
const closed = () => screen.queryByRole("alertdialog") === null;
const news = () => screen.queryByRole("region", { name: "MIDI ファイル" })?.textContent ?? null;
const said = () => document.querySelector(".status")?.textContent;
const sent = (op: Request["op"]) => requests().filter((request) => request.op === op);
/** 読むと `LISTING`、置くと `PLACED`、書くと `WRITTEN` を答える。 */
const answer = (change: Partial<View> = {}) => {
  answering({ midi_listing: LISTING, midi_placed: PLACED, midi_written: WRITTEN, ...change });
};
const drop = async (name: string, paths = [PATH]) => {
  carryTo(name, paths)();
  await settled();
};

beforeEach(async () => {
  serve(view({ project: SONG }));
  vi.mocked(api.pickMidiFile).mockReset().mockResolvedValue(PATH);
  vi.mocked(api.pickMidiFileToSave).mockReset().mockResolvedValue("/tmp/out.mid");
  await renderApp();
  answer();
});

test("a file dropped on an empty slot is read, and the first track that has notes to place is chosen", async () => {
  await drop("Lead シーン1");
  expect(sent("midi_read")).toEqual([{ op: "midi_read", path: PATH }]);
  expect(dialog().getByText("break.mid")).toBeDefined();
  expect(dialog().getByText(/174.00 BPM、4\/4。プロジェクトのテンポと拍子は変えません/u)).toBeDefined();
  const rows = within(dialog().getByRole("list", { name: "ファイルのトラック" })).getAllByRole("button");
  expect(rows.map((row) => row.getAttribute("aria-pressed"))).toEqual(["false", "true", "false"]);
  expect(dialog().getByText("ピッチベンドは入らない")).toBeDefined();
  expect(sent("midi_import")).toEqual([]);
});

test("placing sends one request, closes the dialog and says what did not fit until it is put away", async () => {
  await drop("Lead シーン1");
  await press("置く");
  const order = { path: PATH, from: 2, ...AT };
  expect(sent("midi_import")).toEqual([{ op: "midi_import", order, ...seen(0) }]);
  expect(closed()).toBe(true);
  expect(document.body.textContent).toContain(live(`midi-import --from=2 ${PATH} id:11 id:1`));
  expect(news()).toContain("12 ノートを置きました");
  expect(news()).toContain("1 個は、クリップの終わりで切れる");
  await press("MIDI ファイルの結果を片づける");
  expect(news()).toBeNull();
});

test("one channel of a track can be chosen, and another track starts with all of them", async () => {
  await drop("Lead シーン1");
  expect(dialog().queryByRole("combobox")).toBeNull();
  await press(/Drums/u);
  fireEvent.change(dialog().getByRole("combobox", { name: "チャンネル" }), { target: { value: "10" } });
  await press("置く");
  expect(sent("midi_import")).toMatchObject([{ order: { from: 3, channel: 10 } }]);
  await drop("Lead シーン2");
  await press(/Drums/u);
  expect(dialog().getByRole<HTMLSelectElement>("combobox", { name: "チャンネル" }).value).toBe("all");
});

test("a track without notes to place, and a slot filled meanwhile, say why and send nothing", async () => {
  await drop("Lead シーン1");
  await press(/Late/u);
  expect(dialog().getByText("このトラックには、置けるノートがありません")).toBeDefined();
  await press("置く");
  fireEvent.click(dialog().getByRole("button", { name: /Bass/u }));
  act(() => {
    external(
      { project: project({ tracks: [BASS, { ...LEAD, clips: [summaryOf(clip({ id: 70 })), null] }, VOICE] }) },
      { op: "show" },
    );
  });
  expect(dialog().getByText("このスロットは、もう空ではありません")).toBeDefined();
  await press("置く");
  expect(sent("midi_import")).toEqual([]);
});

test("a file that cannot be read says so in the dialog, and Escape sends nothing more", async () => {
  answering({ kind: "rejected", message: "not a MIDI file" });
  await drop("Lead シーン1");
  expect(dialog().getByRole("alert").textContent).toContain("not a MIDI file");
  await press("置く");
  escape();
  expect(closed()).toBe(true);
  expect(sent("midi_import")).toEqual([]);
});

test("a refused import keeps the dialog and the choice", async () => {
  await drop("Lead シーン1");
  await press(/Drums/u);
  answering({ kind: "rejected", message: "too many notes" });
  await press("置く");
  expect(dialog().getByRole("alert").textContent).toContain("too many notes");
  expect(button(/Drums/u).getAttribute("aria-pressed")).toBe("true");
});

test("two presses in a row place it once", async () => {
  await drop("Lead シーン1");
  const place = button("置く");
  fireEvent.click(place);
  fireEvent.click(place);
  await settled();
  expect(sent("midi_import")).toHaveLength(1);
});

test("a MIDI file is refused on a clip, on an audio track, beside the slots and beside another file", async () => {
  await drop("Bass シーン1");
  expect(said()).toContain("MIDI ファイルは、ノートのトラックの空のスロットに落とします");
  await drop("Voice シーン1");
  carryFiles([PATH], null)();
  await settled();
  await drop("Lead シーン1", [PATH, "/tmp/b.mid"]);
  expect(said()).toContain("1 度に取り込めるのは、ファイル 1 つです");
  expect(closed()).toBe(true);
  expect([...sent("midi_read"), ...sent("asset_import")]).toEqual([]);
  carryTo("Lead シーン1", [PATH]);
  expect(marks("Lead シーン1")).toEqual(["landing"]);
});

test("the empty slot that is open offers to choose a file; giving up the choice does nothing", async () => {
  vi.mocked(api.pickMidiFile).mockResolvedValueOnce(null);
  await drop("Lead シーン1");
  escape();
  await press("MIDI ファイル…");
  expect(closed()).toBe(true);
  await press("MIDI ファイル…");
  expect(dialog().getByText("break.mid")).toBeDefined();
  expect(slot("Lead シーン1")).toBeDefined();
});

test("another document closes the dialog, and a file chosen across it opens nothing", async () => {
  await drop("Lead シーン1");
  act(() => {
    external({ document: NEXT_DOC, project: SONG }, { op: "new" });
  });
  expect(closed()).toBe(true);
  expect(news()).toBeNull();
});

test("the open clip and the song are written where the person says, and the bar tells what was left out", async () => {
  fireEvent.click(slot("Bass シーン1"));
  await settled();
  await press("音を書き出す");
  await press("開いているクリップのノート…");
  expect(api.pickMidiFileToSave).toHaveBeenLastCalledWith("Riff.mid");
  const what = { type: "clip", track: { id: 10 }, scene: { clip: 50 } };
  expect(sent("midi_export")).toEqual([{ op: "midi_export", order: { out: "/tmp/out.mid", what } }]);
  expect(closed()).toBe(true);
  expect(news()).toContain("out.mid を書き出しました · 1 トラック · 12 ノート");
  expect(news()).toContain("オーディオのクリップ 2 個は書いていない");
  await press("音を書き出す");
  await press("曲のノート…");
  expect(sent("midi_export")[1]).toMatchObject({ order: { what: { type: "song" } } });
});

test("without an open clip of notes only the song is offered, and a refusal stays in the dialog", async () => {
  await press("音を書き出す");
  expect(screen.queryByRole("button", { name: "開いているクリップのノート…" })).toBeNull();
  answering({ kind: "rejected", message: "no notes to write" });
  await press("曲のノート…");
  expect(dialog().getByRole("alert").textContent).toContain("no notes to write");
  vi.mocked(api.pickMidiFileToSave).mockResolvedValueOnce(null);
  await press("曲のノート…");
  expect(sent("midi_export")).toHaveLength(1);
});
