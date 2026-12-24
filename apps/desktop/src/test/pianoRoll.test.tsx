// ピアノロールの操作。グリッドの幅を 320px (4 拍 = 16 マス、1 マス 20px) に固定し、送られる Command を確かめる。
import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { PianoRoll } from "../components/PianoRoll";
import { ROW_HEIGHT } from "../logic/rollMath";
import type { Command, Note } from "../types";
import { clip, note, project, track } from "./fixtures";

const AT = { track: 1, scene: 1 };
const NOTE_LABEL = "D2 1 拍目のノート。クリックで削除、ドラッグで移動";
const VELOCITY_LABEL = "D2 1 拍目のノートの強さ";

/** D2 (50) が 1 つあるクリップを開く。表示範囲は C2 (48) から 2 オクターブ。 */
function renderRoll(notes: Note[] = [note({ pitch: 50 })]) {
  const run = vi.fn<(command: Command) => void>();
  const opened = project({ tracks: [track({ clips: [clip({ name: "Riff", notes }), null] })] });
  const { container } = render(<PianoRoll project={opened} selected={AT} run={run} />);
  return { run, container, user: userEvent.setup() };
}

function find(container: HTMLElement, selector: string): Element {
  const found = container.querySelector(selector);
  if (!found) throw new Error(`${selector} が描かれていません`);
  return found;
}

beforeEach(() => {
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 320, 192));
});

test("explains how to open a clip when none is selected", () => {
  const run = vi.fn<(command: Command) => void>();
  render(<PianoRoll project={project()} selected={null} run={run} />);
  expect(screen.getByText(/クリップをクリックするとここでノートを編集できます/u)).toBeDefined();
});

test("shows the clip, its length, its notes and the visible range", () => {
  renderRoll();
  expect(screen.getByText("Bass › Riff")).toBeDefined();
  expect(screen.getByText("4 拍 · 1 ノート")).toBeDefined();
  expect(screen.getByText("B3")).toBeDefined();
  expect(screen.getByText("C2")).toBeDefined();
  expect(screen.getByRole("button", { name: NOTE_LABEL }).style.left).toBe("25%");
  expect(screen.getByRole("slider", { name: VELOCITY_LABEL }).getAttribute("aria-valuenow")).toBe("100");
});

test("clicking an empty cell adds a sixteenth note there", () => {
  const { run, container } = renderRoll();
  fireEvent.click(find(container, ".roll-grid"), { clientX: 45, clientY: 1 });
  expect(run).toHaveBeenCalledExactlyOnceWith({
    type: "note_add",
    ...AT,
    pitch: 71,
    start: 0.5,
    length: 0.25,
    velocity: 100,
  });
});

test("clicking a note without moving removes it", () => {
  const { run } = renderRoll();
  const target = screen.getByRole("button", { name: NOTE_LABEL });
  fireEvent.pointerDown(target, { button: 0, clientX: 25, clientY: 100 });
  fireEvent.pointerUp(target, { clientX: 26, clientY: 100 });
  expect(run).toHaveBeenCalledExactlyOnceWith({ type: "note_remove", ...AT, note: 1 });
});

test("dragging a note moves it and sends one command on release", () => {
  const { run } = renderRoll();
  const target = screen.getByRole("button", { name: NOTE_LABEL });
  fireEvent.pointerDown(target, { button: 0, clientX: 25, clientY: 100 });
  fireEvent.pointerMove(target, { clientX: 65, clientY: 100 - ROW_HEIGHT * 2 });

  expect(run).not.toHaveBeenCalled();
  const moving = screen.getByRole("button", { name: "E2 1.5 拍目のノート。クリックで削除、ドラッグで移動" });
  expect(moving.className).toBe("note dragging");

  fireEvent.pointerUp(moving, { clientX: 65, clientY: 100 - ROW_HEIGHT * 2 });
  expect(run).toHaveBeenCalledExactlyOnceWith({ type: "note_move", ...AT, note: 1, pitch: 52, start: 1.5 });
});

test("dragging the right edge of a note changes its length", () => {
  const { run, container } = renderRoll();
  const edge = find(container, ".note-edge");
  fireEvent.pointerDown(edge, { button: 0, clientX: 24, clientY: 100 });
  fireEvent.pointerMove(edge, { clientX: 64, clientY: 100 });
  fireEvent.pointerUp(edge, { clientX: 64, clientY: 100 });
  expect(run).toHaveBeenCalledExactlyOnceWith({ type: "note_set_length", ...AT, note: 1, length: 0.75 });
});

test("dragging a velocity bar sets the velocity from its height", () => {
  const { run } = renderRoll();
  const bar = screen.getByRole("slider", { name: VELOCITY_LABEL });
  fireEvent.pointerDown(bar, { button: 0, clientX: 82, clientY: 17 });
  expect(bar.getAttribute("aria-valuenow")).toBe("64");
  fireEvent.pointerMove(bar, { clientX: 82, clientY: 0 });
  fireEvent.pointerUp(bar, { clientX: 82, clientY: 0 });
  expect(run).toHaveBeenCalledExactlyOnceWith({ type: "note_set_velocity", ...AT, note: 1, velocity: 127 });
});

test("a cancelled drag sends nothing", () => {
  const { run } = renderRoll();
  const target = screen.getByRole("button", { name: NOTE_LABEL });
  fireEvent.pointerDown(target, { button: 0, clientX: 25, clientY: 100 });
  fireEvent.pointerMove(target, { clientX: 65, clientY: 100 });
  fireEvent.pointerCancel(target);
  fireEvent.pointerUp(screen.getByRole("button", { name: NOTE_LABEL }), { clientX: 65, clientY: 100 });
  expect(run).not.toHaveBeenCalled();
});

test("the toolbar changes the clip length, clears notes and removes the clip", async () => {
  const { run, user } = renderRoll();
  await user.click(screen.getByRole("button", { name: "長さ ÷2" }));
  expect(run).toHaveBeenLastCalledWith({ type: "clip_set_length", ...AT, beats: 2 });
  await user.click(screen.getByRole("button", { name: "長さ ×2" }));
  expect(run).toHaveBeenLastCalledWith({ type: "clip_set_length", ...AT, beats: 8 });
  await user.click(screen.getByRole("button", { name: "全消去" }));
  expect(run).toHaveBeenLastCalledWith({ type: "notes_clear", ...AT });
  await user.click(screen.getByRole("button", { name: "クリップ削除" }));
  expect(run).toHaveBeenLastCalledWith({ type: "clip_clear", ...AT });
});

test("octave buttons move the visible range without sending a command", async () => {
  const { run, user } = renderRoll();
  await user.click(screen.getByRole("button", { name: "表示を 1 オクターブ上げる" }));
  expect(screen.getByText("C3")).toBeDefined();
  expect(screen.getByText("4 拍 · 1 ノート (1 個は表示範囲外)")).toBeDefined();
  expect(screen.queryByRole("button", { name: NOTE_LABEL })).toBeNull();
  await user.click(screen.getByRole("button", { name: "表示を 1 オクターブ下げる" }));
  expect(screen.getByRole("button", { name: NOTE_LABEL })).toBeDefined();
  expect(run).not.toHaveBeenCalled();
});
