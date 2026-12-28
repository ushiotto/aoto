// ピアノロールの操作。グリッドの幅を 320px (4 拍 = 16 マス、1 マス 20px) に固定し、送られる Command を確かめる。
import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi, type Mock } from "vitest";
import { ROW_HEIGHT } from "../logic/rollMath";
import type { Action } from "../logic/action";
import type { Note, Project } from "../types";
import { commandOf, clip, note, project, track, view } from "./fixtures";
import { Keys } from "./keys";
import { releasePointerCapture, setPointerCapture } from "./pointerCapture";
import { StillRoll } from "./StillRoll";

/** 開いているスロット: トラック 10 の、シーン 1 の行。 */
const SELECTED = { track: 10, scene: 1 };
/** Command の中での書き方: トラックもクリップ (50) もノート (100) も ID。 */
const AT = { track: { id: 10 }, scene: { clip: 50 } };
const NOTE = { id: 100 };
const NOTE_LABEL = "D2 1 拍目のノート。クリックで削除、ドラッグで移動";
const VELOCITY_LABEL = "D2 1 拍目のノートの強さ";

/** D2 (50) が 1 つあるクリップを開く。表示範囲は C2 (48) から 2 オクターブ。 */
const opened = (notes: Note[]) => project({ tracks: [track({ clips: [clip({ name: "Riff", notes }), null] })] });

type Run = Mock<(action: Action) => void>;
/** 最後に `run` に渡された操作が、`now` に対して送る Command。 */
const sent = (run: Run, now: Project) => commandOf(run.mock.lastCall?.[0] ?? (() => null), now);
/** 1 度だけ渡された操作の、送る Command。 */
function sentOnce(run: Run, now = opened([note({ pitch: 50 })])) {
  expect(run).toHaveBeenCalledOnce();
  return sent(run, now);
}

function renderRoll(notes: Note[] = [note({ pitch: 50 })]) {
  const run = vi.fn<(action: Action) => void>();
  const { container, rerender } = render(
    <StillRoll view={view({ project: opened(notes) })} selected={SELECTED} run={run} />,
  );
  /** CLI などが外から変えたあとのプロジェクトで描き直す。 */
  const change = (next: Project) => {
    rerender(<StillRoll view={view({ project: next })} selected={SELECTED} run={run} />);
  };
  return { run, container, change, user: userEvent.setup() };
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
  const run = vi.fn<(action: Action) => void>();
  render(<StillRoll view={view()} selected={null} run={run} />);
  expect(screen.getByText(/クリップをクリックすると開きます/u)).toBeDefined();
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
  expect(run).toHaveBeenCalledExactlyOnceWith({ type: "note_remove", ...AT, note: NOTE });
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
  expect(sentOnce(run)).toEqual({ type: "note_move", ...AT, note: NOTE, pitch: 52, start: 1.5 });
});

test("dragging the right edge of a note changes its length", () => {
  const { run, container } = renderRoll();
  const edge = find(container, ".note-edge");
  fireEvent.pointerDown(edge, { button: 0, clientX: 24, clientY: 100 });
  fireEvent.pointerMove(edge, { clientX: 64, clientY: 100 });
  fireEvent.pointerUp(edge, { clientX: 64, clientY: 100 });
  expect(sentOnce(run)).toEqual({ type: "note_set_length", ...AT, note: NOTE, length: 0.75 });
});

test("dragging a velocity bar sets the velocity from its height", () => {
  const { run } = renderRoll();
  const bar = screen.getByRole("slider", { name: VELOCITY_LABEL });
  fireEvent.pointerDown(bar, { button: 0, clientX: 82, clientY: 17 });
  expect(bar.getAttribute("aria-valuenow")).toBe("64");
  fireEvent.pointerMove(bar, { clientX: 82, clientY: 0 });
  fireEvent.pointerUp(bar, { clientX: 82, clientY: 0 });
  expect(sentOnce(run)).toEqual({ type: "note_set_velocity", ...AT, note: NOTE, velocity: 127 });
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

test("Escape in the middle of a drag puts the note back and sends nothing, wherever the focus is", () => {
  const run = vi.fn<(action: Action) => void>();
  render(
    <Keys>
      <StillRoll view={view({ project: opened([note({ pitch: 50 })]) })} selected={SELECTED} run={run} />
    </Keys>,
  );
  const target = screen.getByRole("button", { name: NOTE_LABEL });
  fireEvent.pointerDown(target, { button: 0, clientX: 25, clientY: 100 });
  fireEvent.pointerMove(target, { clientX: 65, clientY: 100 });
  expect(screen.getByRole("button", { name: /^D2 1.5 拍目のノート/u }).className).toBe("note dragging");

  fireEvent.keyDown(document.body, { key: "Escape" });
  expect(screen.getByRole("button", { name: NOTE_LABEL }).className).toBe("note");
  fireEvent.pointerUp(screen.getByRole("button", { name: NOTE_LABEL }), { clientX: 65, clientY: 100 });
  expect(run).not.toHaveBeenCalled();
  // ドラッグしていないあいだの Escape は、何もしない。
  fireEvent.keyDown(document.body, { key: "Escape" });
  expect(run).not.toHaveBeenCalled();
});

test("the toolbar changes the clip length, clears notes and removes the clip", async () => {
  const { run, user } = renderRoll();
  // 長さは、いまの長さから決まる操作: 送るときの中身 (ここでは、開いているクリップの 4 拍) から Command になる。
  const now = opened([note({ pitch: 50 })]);
  await user.click(screen.getByRole("button", { name: "長さ ÷2" }));
  expect(sent(run, now)).toEqual({ type: "clip_set_length", ...AT, beats: 2 });
  await user.click(screen.getByRole("button", { name: "長さ ×2" }));
  expect(sent(run, now)).toEqual({ type: "clip_set_length", ...AT, beats: 8 });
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

// CLI がドラッグ中のノートを消したら、ドラッグはそこで終わる: 何も送らず、ポインターを放し、つかんでいた状態を捨てる。
test.each([
  ["moving", () => screen.getByRole("button", { name: NOTE_LABEL })],
  ["resizing", (container: HTMLElement) => find(container, ".note-edge")],
  ["setting the velocity of", () => screen.getByRole("slider", { name: VELOCITY_LABEL })],
] as const)("a note deleted from outside while %s it ends the drag: nothing is sent", (_kind, grab) => {
  const other = note({ id: 101, pitch: 55, start: 2 });
  const { run, container, change } = renderRoll([note({ pitch: 50 }), other]);
  const target = grab(container);
  fireEvent.pointerDown(target, { button: 0, pointerId: 7, clientX: 25, clientY: 100 });
  fireEvent.pointerMove(target, { pointerId: 7, clientX: 65, clientY: 80 });
  expect(setPointerCapture).toHaveBeenCalledExactlyOnceWith(7);

  // 消えたあと、同じ位置 (並びの 1 番め) には別のノートが来る。
  change(opened([other]));
  expect(releasePointerCapture).toHaveBeenCalledExactlyOnceWith(7);
  expect(container.querySelector(".dragging")).toBeNull();

  // 離しても、残ったノートの上で離しても、何も送らない。
  fireEvent.pointerUp(container, { pointerId: 7, clientX: 65, clientY: 80 });
  fireEvent.pointerUp(screen.getByRole("button", { name: /^G2 2 拍目のノート/u }), { pointerId: 7, clientX: 65 });
  expect(run).not.toHaveBeenCalled();

  // Undo などで同じノートが戻ってきても、終わったドラッグは続かない (もとの場所に、動かす前の姿で出る)。
  change(opened([note({ pitch: 50 }), other]));
  expect(container.querySelector(".dragging")).toBeNull();
  expect(screen.getByRole("button", { name: NOTE_LABEL }).style.left).toBe("25%");
  fireEvent.pointerUp(screen.getByRole("button", { name: NOTE_LABEL }), { pointerId: 7, clientX: 65, clientY: 80 });
  expect(run).not.toHaveBeenCalled();
});

test("a clip deleted from outside in the middle of a drag closes the editor: nothing is sent", () => {
  const { run, container, change } = renderRoll();
  const target = screen.getByRole("button", { name: NOTE_LABEL });
  fireEvent.pointerDown(target, { button: 0, pointerId: 7, clientX: 25, clientY: 100 });
  fireEvent.pointerMove(target, { pointerId: 7, clientX: 65, clientY: 100 });

  change(project({ tracks: [track({ clips: [null, null] })] }));
  expect(screen.getByText(/クリップをクリックすると開きます/u)).toBeDefined();
  expect(releasePointerCapture).toHaveBeenCalledExactlyOnceWith(7);
  fireEvent.pointerUp(container, { pointerId: 7, clientX: 65, clientY: 100 });
  expect(run).not.toHaveBeenCalled();
});

test("notes added in front from outside do not change which note a drag moves", () => {
  const { run, change } = renderRoll();
  const target = screen.getByRole("button", { name: NOTE_LABEL });
  fireEvent.pointerDown(target, { button: 0, clientX: 25, clientY: 100 });
  fireEvent.pointerMove(target, { clientX: 65, clientY: 100 - ROW_HEIGHT * 2 });
  // CLI が、並びの前にノートを足す。つかんでいるノート (ID 100) は 2 番めになる。
  const now = opened([note({ id: 101, pitch: 60, start: 3 }), note({ pitch: 50 })]);
  change(now);

  const moving = screen.getByRole("button", { name: "E2 1.5 拍目のノート。クリックで削除、ドラッグで移動" });
  expect(moving.className).toBe("note dragging");
  fireEvent.pointerUp(moving, { clientX: 65, clientY: 100 - ROW_HEIGHT * 2 });
  expect(sentOnce(run, now)).toEqual({ type: "note_move", ...AT, note: NOTE, pitch: 52, start: 1.5 });
});
