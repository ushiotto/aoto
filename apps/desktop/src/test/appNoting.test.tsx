// 弾いた音をノートに録る画面: 空のスロットと開いたクリップから始め、帯で終え、結果を片づける。閉じる前には、先に置く。
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { Track } from "../types";
import {
  answering,
  askToClose,
  external,
  lastRequest,
  live,
  renderApp,
  requests,
  seen,
  sent,
  serve,
} from "./appHarness";
import { app } from "./appRole";
import { settled } from "./chainHarness";
import { clip, project, track, view } from "./fixtures";
import { noteRecorded, noteRecording } from "./recordingScene";
import { button, press } from "./screenSteps";

vi.mock(import("../api"));

const RIFF = clip({ id: 50, name: "Riff" });
/** Bass の、シーン 1 に Riff、シーン 2 は空。 */
const stage = (armed = true, change: Partial<Track> = {}) => {
  const own = track({ clips: [RIFF, null], ...change });
  return project({ tracks: [{ ...own, strip: { ...own.strip, armed } }] });
};
const bar = () => screen.queryByRole("region", { name: /^ノートの録音/u });
const DOC = { expected_document: "00000000000000a1.0" };
const slot = (scene: number) => ({ track: { id: 10 }, scene: { id: scene } });
const open = async (name: string) => {
  const cell = await button(name);
  fireEvent.click(cell, { detail: 1 });
  fireEvent.doubleClick(cell, { detail: 2 });
  await settled();
};
/** 開いたスロットの下の、空のスロットを、作らずに選ぶ。 */
const below = async (name: string) => {
  await open(name);
  fireEvent.keyDown(screen.getByRole("button", { name }), { key: "ArrowDown" });
  await settled();
};

/** 1 度めの `record_stop` には、境界を待っていると答え、2 度めで置く。 */
const endingAtTheSecond = (): Extract<Parameters<typeof answering>[0], (...given: never) => unknown> => {
  let asked = 0;
  return (request, current) => {
    if (request.op !== "record_stop") return {};
    asked += 1;
    if (asked === 1) return { note_recording: noteRecording({ track: 10, stopping: true }) };
    delete current.note_recording;
    return { revision: current.revision + 1, dirty: true, note_recorded: noteRecorded({ track: 10 }) };
  };
};

beforeEach(() => {
  serve(view({ project: stage() }));
});

test("an open note clip is recorded over, with the grid that was chosen, and the same CLI line", async () => {
  await renderApp();
  await open("Bass シーン1 Riff");
  fireEvent.change(screen.getByRole("combobox", { name: "録りながら、始まりを寄せる格子" }), {
    target: { value: "1/16" },
  });
  await press("重ねて録る");
  await settled();
  expect(lastRequest()).toEqual({ op: "record_start", slot: slot(1), quantize: "1/16", ...seen(0) });
  expect(screen.getByText(live("record-start id:10 id:1 --quantize 1/16"))).toBeDefined();
  // 録っていると言うのは、アプリだけ。
  expect(bar()).toBeNull();
});

test("a clip of a track that is not armed offers no recording", async () => {
  serve(view({ project: stage(false) }));
  await renderApp();
  await open("Bass シーン1 Riff");
  expect(screen.queryByRole("button", { name: "重ねて録る" })).toBeNull();
  // 対象にするのは、トラックの R。帯は狭いので、ここには出さない。
  expect(screen.queryByRole("button", { name: "録音の対象にする" })).toBeNull();
});

test("the bar tells the progress, ends the recording it shows, and lets the result be put away", async () => {
  await renderApp();
  act(() => {
    external({ note_recording: noteRecording({ track: 10, notes: 7 }) }, { op: "show" });
  });
  expect(bar()?.textContent).toContain("Bass › シーン 2 · 7 音");
  expect((await button("Bass シーン2 録音中")).className).toContain("recording");
  await press("ノートの録音を終える");
  await settled();
  expect(lastRequest()).toEqual({ op: "record_stop", take: "notes-1", ...DOC });
  act(() => {
    external({ note_recording: noteRecording({ track: 10, stopping: true }) }, { op: "show" });
  });
  expect(await button("ノートの録音を終える")).toHaveProperty("disabled", true);
  delete app.current.note_recording;
  act(() => {
    external({ note_recorded: noteRecorded({ track: 10 }) }, { op: "show" });
  });
  expect(bar()?.textContent).toContain("ノートを録りました (3 個)");
  await press("ノートの録音の結果を片づける");
  expect(bar()).toBeNull();
});

test("closing places the notes at once and then asks about the document with them", async () => {
  serve(view({ project: stage(), dirty: true, note_recording: noteRecording({ track: 10 }) }));
  await renderApp();
  answering(endingAtTheSecond());
  askToClose();
  const dialog = await screen.findByRole("alertdialog", { name: "保存していない変更があります" });
  const stop = { op: "record_stop", take: "notes-1", ...DOC };
  expect(requests()).toEqual([stop, stop]);
  within(dialog).getByRole("button", { name: "保存しない" }).click();
  await waitFor(() => {
    expect(requests().at(-1)).toMatchObject({ op: "quit", discard: true });
  });
});

test("an empty slot arms its track with the same button that then records, and says why it could not", async () => {
  serve(view({ project: stage(false) }));
  await renderApp();
  await below("Bass シーン1 Riff");
  const arm = screen.getByRole("button", { name: "録音の対象にする" });
  arm.focus();
  answering(() => ({ project: stage(), revision: 1 }));
  fireEvent.click(arm, { detail: 1 });
  await settled();
  expect(sent()).toEqual({ type: "track_set_arm", track: { id: 10 }, armed: true });
  const record = await button("弾いて録る");
  expect(document.activeElement).toBe(record);
  answering({ kind: "audio", message: "the output is not running" });
  fireEvent.click(record, { detail: 1 });
  await settled();
  expect(lastRequest()).toEqual({ op: "record_start", slot: slot(2), ...seen(1) });
  expect(screen.getByRole("alert").textContent).toContain("the output is not running");
});
