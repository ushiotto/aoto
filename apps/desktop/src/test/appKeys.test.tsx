// キーボードの操作を、画面全体で確かめる: キーは、ボタンと同じ依頼になる。入力欄の中・変換中・ダイアログの下では効かない。
import { fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { answering, applying, live, renderApp, requests, seen, sent, serve } from "./appHarness";
import { clip, note, project, track, view } from "./fixtures";

vi.mock(import("../api"));

/** トラック 10 のシーン 1 に、ノート 1 つ (ID 100、C2、1 拍め) のクリップ (ID 50)。 */
const SONG = project({
  tracks: [
    track({ clips: [clip({ name: "Riff", notes: [note({ id: 100, pitch: 48, start: 1 })] }), null] }),
    track({ id: 11, name: "Drums", instrument: "kick" }),
  ],
});
const RIFF = "Bass シーン1 Riff";
const AT = { track: { id: 10 }, scene: { clip: 50 } };

beforeEach(() => {
  serve(view({ project: SONG }));
});

const grid = () => screen.getByRole("main");
const bar = () => screen.getByRole("slider", { name: /^C2 1 拍目のノートの強さ/u });
const commands = () => requests().flatMap((request) => (request.op === "dispatch" ? [request.command] : []));
/** 窓に届くキー (押しっぱなし・変換中を、そのまま書ける)。 */
const keydown = (init: KeyboardEventInit, target: Element = document.body) =>
  fireEvent.keyDown(target, { bubbles: true, ...init });

test("⌘Z and ⇧⌘Z send the same requests as the Undo and Redo buttons", async () => {
  const user = await renderApp();
  await user.keyboard("{Meta>}z{/Meta}");
  expect(await screen.findByText(live("undo"))).toBeDefined();
  await user.keyboard("{Meta>}{Shift>}z{/Shift}{/Meta}");
  expect(await screen.findByText(live("redo"))).toBeDefined();
  expect(requests()).toEqual([
    { op: "dispatch", command: { type: "undo" }, ...seen() },
    { op: "dispatch", command: { type: "redo" }, ...seen() },
  ]);
});

test("nothing typed into a name field triggers a shortcut: letters, Space, Delete, arrows and ⌘Z stay in the field", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: RIFF }));
  const before = requests().length;
  await user.dblClick(screen.getByRole("button", { name: "Bass の名前を変える" }));
  const input = screen.getByRole<HTMLInputElement>("textbox", { name: "Bass の新しい名前" });
  await user.keyboard("Sub z{Backspace}{Delete}{ArrowLeft}{ArrowUp}{ArrowDown}{ArrowRight} x");
  expect(input.value).toBe("Sub  x");
  // ⌘Z は、欄の中の取り消し: 登録簿は手を出さず (既定の動きを止めない)、Undo を送らない。
  expect(keydown({ key: "z", metaKey: true }, input)).toBe(true);
  expect(keydown({ key: "a" }, input)).toBe(true);
  expect(keydown({ key: " " }, input)).toBe(true);
  expect(requests()).toHaveLength(before);
  // 欄の外では、同じ ⌘Z を登録簿が引き受ける。
  expect(keydown({ key: "z", metaKey: true, repeat: true, shiftKey: true, altKey: false })).toBe(false);
  expect(requests()).toHaveLength(before + 1);
  // 欄の編集に使わないキーは、欄の中でも効く。Enter は、名前を確定する。
  await user.keyboard("{Enter}");
  await vi.waitFor(() => {
    expect(sent()).toEqual({ type: "track_rename", track: { id: 10 }, name: "Sub  x" });
  });
});

test("a select keeps its arrows, Space and Enter", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: RIFF }));
  const before = requests().length;
  screen.getByRole("combobox", { name: "Bass の音源" }).focus();
  await user.keyboard("{ArrowDown}{ArrowUp} {Backspace}");
  expect(requests()).toHaveLength(before);
});

test("a key pressed while composing text (IME) triggers nothing", async () => {
  serve(view({ project: SONG, path: "/Users/me/song.aoto" }));
  await renderApp();
  keydown({ key: "s", metaKey: true, isComposing: true });
  keydown({ key: "z", metaKey: true, isComposing: true });
  keydown({ key: " ", isComposing: true });
  await Promise.resolve();
  expect(requests()).toEqual([]);
  keydown({ key: "z", metaKey: true });
  await vi.waitFor(() => {
    expect(commands()).toEqual([{ type: "undo" }]);
  });
});

test("a held ⌘Z undoes once per repeat, each expecting what the one before produced; a held ⌘S saves once", async () => {
  serve(view({ project: SONG, path: "/Users/me/song.aoto", revision: 5 }));
  answering(applying(SONG));
  await renderApp();
  keydown({ key: "z", metaKey: true });
  keydown({ key: "z", metaKey: true, repeat: true });
  keydown({ key: "z", metaKey: true, repeat: true });
  await vi.waitFor(() => {
    expect(requests()).toHaveLength(3);
  });
  expect(requests()).toMatchObject([
    { command: { type: "undo" }, expected_revision: 5 },
    { command: { type: "undo" }, expected_revision: 6 },
    { command: { type: "undo" }, expected_revision: 7 },
  ]);
  keydown({ key: "s", metaKey: true });
  keydown({ key: "s", metaKey: true, repeat: true });
  keydown({ key: "s", metaKey: true, repeat: true });
  await screen.findByText(live("save /Users/me/song.aoto", 8));
  expect(requests().filter((request) => request.op === "save")).toHaveLength(1);
});

test("Space on a focused button presses the button instead", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: RIFF }));
  screen.getByRole("button", { name: "Undo" }).focus();
  await user.keyboard(" ");
  expect(sent()).toEqual({ type: "undo" });
});

test("in the session the arrows move the selection without sending anything, and Delete clears the selected clip", async () => {
  const user = await renderApp();
  grid().focus();
  await user.keyboard("{ArrowDown}");
  expect(screen.getByRole("button", { name: RIFF }).className).toContain("selected");
  await user.keyboard("{ArrowRight}");
  expect(screen.getByRole("button", { name: "Drums シーン1 空" }).className).toContain("selected");
  await user.keyboard("{Delete}");
  expect(requests()).toEqual([]);
  await user.keyboard("{ArrowLeft}{Backspace}");
  await vi.waitFor(() => {
    expect(commands()).toEqual([{ type: "clip_clear", ...AT }]);
  });
});

test("in the piano roll the arrows nudge the focused note and Delete removes it; the clip stays", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: RIFF }));
  const before = requests().length;
  screen.getByRole("button", { name: /^C2 1 拍目のノート/u }).focus();
  await user.keyboard("{ArrowRight}");
  await vi.waitFor(() => {
    expect(sent()).toEqual({ type: "note_move", ...AT, note: { id: 100 }, pitch: 48, start: 1.25 });
  });
  await user.keyboard("{ArrowUp}");
  await vi.waitFor(() => {
    expect(sent()).toEqual({ type: "note_move", ...AT, note: { id: 100 }, pitch: 49, start: 1 });
  });
  await user.keyboard("{Backspace}");
  await vi.waitFor(() => {
    expect(sent()).toEqual({ type: "note_remove", ...AT, note: { id: 100 } });
  });
  expect(
    commands()
      .slice(before)
      .map((command) => command.type),
  ).toEqual(["note_move", "note_move", "note_remove"]);
});

test("on a bar of the strengths the arrows change how strong the note is, in one step, and move nothing", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: RIFF }));
  const before = requests().length;
  const was = Number(bar().getAttribute("aria-valuenow"));
  bar().focus();
  await user.keyboard("{ArrowUp}");
  await vi.waitFor(() => {
    expect(sent()).toEqual({ type: "note_set_velocity", ...AT, note: { id: 100 }, velocity: was + 1 });
  });
  await user.keyboard("{Shift>}{ArrowDown}{/Shift}{ArrowRight}");
  await vi.waitFor(() => {
    expect(sent()).toEqual({ type: "note_set_velocity", ...AT, note: { id: 100 }, velocity: was - 10 });
  });
  expect(document.activeElement).toBe(bar());
  const since = requests().slice(before);
  expect(since).toHaveLength(2);
  // 同じ合言葉なので、アプリの中では Undo の 1 段。
  const gesture: unknown = expect.stringMatching(/^0a1:loud:50:100:/u);
  expect(since).toEqual([expect.objectContaining({ gesture }), expect.objectContaining({ gesture })]);
});
