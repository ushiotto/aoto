// スロットの中身が届かなかったトラック: 分かるまで、ボタンでもキーでも、そこにあるクリップを変えられない。開いている欄は、そのまま。
import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { answering, external, requests, sent } from "./appHarness";
import { advance, app, forWindow } from "./appRole";
import { down, move, settled, up } from "./chainHarness";
import { clip, note, track } from "./fixtures";
import { contentReads, HOOK, notes, onlyNote, openRiff, songOf } from "./openClipSteps";

vi.mock(import("../api"));

beforeEach(openRiff);

const slots = () => screen.queryAllByRole("button", { name: /^Bass シーン/u });
const key = (name: string, more: object = {}) => fireEvent.keyDown(screen.getByRole("main"), { key: name, ...more });

/**
 * 外で Bass のスロットが変わったが、その知らせは届かず、次の知らせには番号だけが付く。開いているクリップの中身は
 * `riffNotes`。戻り値を呼ぶと、読み直した答えが届く。
 */
async function loseSlots(riffNotes = [note({ id: 101, pitch: 48 })]) {
  const song = songOf(HOOK);
  const [bass = track(), lead = track()] = song.tracks;
  const riff = clip({ id: 50, name: "Riff", notes: riffNotes });
  const changed = { ...bass, clips: track({ clips: [riff, clip({ id: 52, name: "New" })] }).clips };
  const execute = vi.mocked(api.execute).getMockImplementation();
  let open: (() => void) | undefined;
  const gate = new Promise<void>((resolve) => {
    open = resolve;
  });
  vi.mocked(api.execute).mockImplementation(async (request) => {
    if (request.op === "show") await gate;
    const outcome = await execute?.(request);
    if (!outcome) throw new Error("no app");
    return outcome;
  });
  forWindow(advance({ revision: 1, project: { ...song, tracks: [changed, lead] } }));
  act(() => {
    external({}, { op: "audio_restart" });
  });
  await settled();
  expect(slots()).toEqual([]);
  return async () => {
    open?.();
    await settled();
    expect(slots()).toHaveLength(app.current.project.scenes.length);
  };
}

test("no key changes what is in slots that are not known, and the chosen one is still chosen after", async () => {
  key("c", { metaKey: true });
  const deliver = await loseSlots();
  expect(screen.getAllByText("読んでいます")).toHaveLength(1);
  for (const [name, more] of [
    ["Delete", {}],
    ["Backspace", {}],
    ["Enter", {}],
    ["d", { metaKey: true }],
    ["D", { metaKey: true, shiftKey: true }],
    ["M", { metaKey: true, shiftKey: true }],
    ["v", { metaKey: true }],
  ] as const)
    key(name, more);
  await settled();
  expect(requests()).toEqual([]);
  // 無くなったのではない。
  expect(document.body.textContent).not.toContain("もう無いか");
  await deliver();
  expect(requests()).toEqual([]);
  key("Delete");
  await settled();
  expect(sent()).toMatchObject({ type: "clip_clear", track: { id: 10 }, scene: { clip: 50 } });
});

test("the open clip stays open, and what is done to it is sent when its slot is known", async () => {
  const before = onlyNote();
  before.focus();
  const deliver = await loseSlots();
  expect(notes()).toEqual(["C2"]);
  expect(onlyNote()).toBe(before);
  expect(document.activeElement).toBe(before);
  answering((_, current) => ({ revision: current.revision + 1 }));
  fireEvent.keyDown(onlyNote(), { key: "ArrowUp" });
  await settled();
  expect(requests()).toEqual([]);
  await deliver();
  expect(sent()).toMatchObject({ type: "note_move", scene: { clip: 50 }, note: { id: 101 }, pitch: 49 });
  // 開いたままだったので、読み直さない。
  expect(contentReads()).toBe(0);
});

test("a note that is being dragged is still held, and lands where it is let go", async () => {
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 320, 192));
  const held = onlyNote();
  down(held, 25, 100);
  move(held, 65, 100);
  expect(held.ariaLabel).toContain("C2 1.5 拍目");
  const deliver = await loseSlots();
  expect([onlyNote(), held.ariaLabel?.slice(0, 6)]).toEqual([held, "C2 1.5"]);
  move(held, 105, 100);
  up(held, 105, 100);
  await settled();
  expect(requests()).toEqual([]);
  await deliver();
  expect(requests()).toHaveLength(1);
  expect(sent()).toMatchObject({ type: "note_move", scene: { clip: 50 }, note: { id: 101 }, start: 2 });
});

test("an open clip that changed unseen is not edited from what was drawn: the app is asked for that state", async () => {
  const deliver = await loseSlots([note({ id: 101, pitch: 60 })]);
  expect(notes()).toEqual(["C2"]);
  fireEvent.keyDown(onlyNote(), { key: "ArrowUp" });
  await deliver();
  expect(requests()).toMatchObject([{ expected_revision: 0, command: { type: "note_move", note: { id: 101 } } }]);
});

const sceneRow = () => document.querySelector<HTMLElement>("[data-scene] .scene-number") ?? document.body;
const question = () => screen.getByRole("alertdialog");

test("a scene is not removed while it is not known which clips go with it, and is asked about again after", async () => {
  const deliver = await loseSlots();
  sceneRow().focus();
  fireEvent.keyDown(sceneRow(), { key: "Delete" });
  expect(question().textContent).toContain("読んでいます");
  fireEvent.click(screen.getByRole("button", { name: "Yes" }));
  await settled();
  expect(requests()).toEqual([]);
  await deliver();
  expect(requests()).toEqual([]);
  expect(question().textContent).toContain("(2)?");
  fireEvent.click(screen.getByRole("button", { name: "Yes" }));
  await settled();
  expect(sent()).toMatchObject({ type: "scene_remove", scene: { id: 1 } });
});

test("a question about a scene that was open before is not answered by what was known then", async () => {
  sceneRow().focus();
  fireEvent.keyDown(sceneRow(), { key: "Delete" });
  expect(question().textContent).toContain("Remove (2)?");
  await loseSlots();
  fireEvent.click(screen.getByRole("button", { name: "Yes" }));
  await settled();
  expect(requests()).toEqual([]);
});
