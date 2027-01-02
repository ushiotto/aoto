// シーンの行: 番号がつまみ。どの操作も 1 つの依頼で、終われば、触ったシーンの番号にフォーカスが残る。名前を押せば鳴り、番号を押しても鳴らない。
import { knownClips } from "../logic/clips";
import { slots } from "./summary";
import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { inOrder } from "../logic/sceneDrag";
import type { Command, Project, Scene } from "../types";
import { answering, external, renderApp, requests, serve } from "./appHarness";
import { down, hold, move, settled, up } from "./chainHarness";
import { clip, project, track, view } from "./fixtures";

vi.mock(import("../api"));

const [A, B, C] = [
  { id: 1, name: "Intro" },
  { id: 2, name: "Drop" },
  { id: 3, name: "Outro" },
];
const SONG = project({
  scenes: [A, B, C],
  tracks: [track({ clips: [clip({ id: 50, name: "Riff" }), clip({ id: 51, name: "Fill" }), null] })],
});

/** `scene` を `at` 番め (0 始まり) に足した中身。クリップは空。 */
const having = (now: Project, at: number, scene: Scene): Project => ({
  ...now,
  scenes: now.scenes.toSpliced(at, 0, scene),
  tracks: now.tracks.map((own) => ({ ...own, clips: slots(knownClips(own).toSpliced(at, 0, null)) })),
});
const without = (now: Project, id: number): Project => {
  const at = now.scenes.findIndex((scene) => scene.id === id);
  return {
    ...now,
    scenes: now.scenes.toSpliced(at, 1),
    tracks: now.tracks.map((own) => ({ ...own, clips: slots(knownClips(own).toSpliced(at, 1)) })),
  };
};
const ordered = (now: Project, order: number[]) => inOrder(view({ project: now }), order).project;
const AFTER: Partial<Record<Command["type"], Project>> = {
  scene_move: ordered(SONG, [2, 1, 3]),
  scene_duplicate: having(SONG, 2, { id: 9, name: "Drop" }),
  scene_insert: having(SONG, 2, { id: 9, name: "Scene 4" }),
  scene_remove: without(SONG, 2),
};

beforeEach(async () => {
  serve(view({ project: SONG }));
  answering((request) => ({
    project: (request.op === "dispatch" ? AFTER[request.command.type] : undefined) ?? SONG,
  }));
  await renderApp();
});

const row = (id: number) => document.querySelector<HTMLElement>(`[data-scene="${id}"]`) ?? document.body;
const handle = (id: number) => row(id).querySelector<HTMLElement>(".scene-number") ?? document.body;
const focused = () => document.activeElement?.closest<HTMLElement>("[data-scene]")?.dataset["scene"];
const names = () => Array.from(document.querySelectorAll(".scene-row .scene"), (own) => own.textContent);
const sent = () => requests().flatMap((request) => (request.op === "dispatch" ? [request.command] : []));
const key = async (name: string, held: object = {}) => {
  fireEvent.keyDown(document.activeElement ?? document.body, { key: name, ...held });
  await settled();
};
const laidOut = () => {
  for (const [at, own] of document.querySelectorAll("[data-scene]").entries())
    vi.spyOn(own, "getBoundingClientRect").mockReturnValue(new DOMRect(0, at * 20, 160, 20));
};
const DROP = { id: 2 };
const CMD = { metaKey: true };

test.each([
  ["⌘↑", "ArrowUp", CMD, { type: "scene_move", scene: DROP, position: 1 }, "2"],
  ["⌘↓", "ArrowDown", CMD, { type: "scene_move", scene: DROP, position: 3 }, "2"],
  ["⌘D", "d", CMD, { type: "scene_duplicate", scene: DROP }, "9"],
  ["⇧⌘M", "m", { ...CMD, shiftKey: true }, { type: "scene_insert", position: 3, name: "Scene 4" }, "9"],
] as const)(
  "%s on a scene sends one command and keeps the focus on what it made",
  async (_, name, held, command, at) => {
    handle(2).focus();
    await key(name, held);
    expect(sent()).toEqual([command]);
    expect(focused()).toBe(at);
    expect(document.activeElement?.className).toBe("scene-number");
  },
);

test("the arrows go from scene to scene and send nothing", async () => {
  handle(2).focus();
  await key("ArrowDown");
  expect(focused()).toBe("3");
  await key("ArrowDown");
  expect(focused()).toBe("3");
  await key("ArrowUp");
  await key("ArrowUp");
  expect(focused()).toBe("1");
  expect(sent()).toEqual([]);
});

test("removing asks first, with the number of clips, and hands the focus to the next scene", async () => {
  handle(2).focus();
  await key("Delete");
  expect(screen.getByRole("alertdialog").textContent).toContain("Remove (1)?");
  // もう 1 度押しても、尋ねているあいだは、何も消えない。
  await key("Delete");
  expect(sent()).toEqual([]);
  fireEvent.click(screen.getByRole("button", { name: "Yes" }));
  await settled();
  expect(sent()).toEqual([{ type: "scene_remove", scene: DROP }]);
  expect(focused()).toBe("3");
});

test("the question is asked again when the clips of the scene change meanwhile", async () => {
  fireEvent.click(screen.getByRole("button", { name: "シーン Drop を消す" }));
  act(() => {
    external({ project: { ...SONG, tracks: [track({ clips: [null, null, null] })] }, revision: 1 }, { op: "show" });
  });
  await settled();
  expect(screen.getByRole("alertdialog").textContent).toContain("Now (0)?");
  expect(document.activeElement?.textContent).toBe("No");
});

test("Delete and ⌘D on a slot are for its clip, never for the row; on a handle for the row, never for the clip", async () => {
  fireEvent.click(screen.getByRole("button", { name: "Bass シーン1 Riff" }));
  document.querySelector<HTMLElement>("main.session")?.focus();
  await key("d", CMD);
  await key("Delete");
  expect(sent().map(({ type }) => type)).toEqual(["clip_launch", "clip_duplicate", "clip_clear"]);
  const before = sent().length;
  handle(1).focus();
  await key("Delete");
  await key("Escape");
  await key("d", CMD);
  expect(
    sent()
      .slice(before)
      .map(({ type }) => type),
  ).toEqual(["scene_duplicate"]);
});

test("a double click on the number renames and launches nothing; the name launches", async () => {
  laidOut();
  for (const event of [down, up]) event(handle(2), 5, 25);
  fireEvent.click(handle(2));
  fireEvent.doubleClick(handle(2));
  expect(sent()).toEqual([]);
  const field = screen.getByRole("textbox", { name: "Drop の新しい名前" });
  fireEvent.change(field, { target: { value: "Bridge" } });
  await key("Enter");
  expect(sent()).toEqual([{ type: "scene_rename", scene: DROP, name: "Bridge" }]);
  expect(focused()).toBe("2");
  fireEvent.click(screen.getByRole("button", { name: "Drop" }));
  await settled();
  expect(sent().at(-1)).toEqual({ type: "scene_launch", scene: DROP });
});

test("a dragged row shows where it lands, sends once, and stays there with its clips until the answer", async () => {
  laidOut();
  down(handle(2), 5, 30);
  expect(focused()).toBe("2");
  move(handle(2), 5, 4);
  expect([row(1).className, row(2).className]).toEqual(["scene-row drop-before", "scene-row dragging"]);
  const answer = hold();
  up(handle(2), 5, 4);
  expect(names()).toEqual(["Drop", "Intro", "Outro"]);
  expect(Array.from(document.querySelectorAll(".clip"), (own) => own.textContent)[0]).toContain("Fill");
  await answer();
  expect(sent()).toEqual([{ type: "scene_move", scene: DROP, position: 1 }]);
  expect([names(), focused()]).toEqual([["Drop", "Intro", "Outro"], "2"]);
});

test("Escape lets go of a row, and a row put back into its place sends nothing", async () => {
  laidOut();
  down(handle(2), 5, 30);
  move(handle(2), 5, 4);
  await key("Escape");
  up(handle(2), 5, 4);
  down(handle(2), 5, 30);
  move(handle(2), 5, 4);
  move(handle(2), 5, 32);
  up(handle(2), 5, 32);
  await settled();
  expect(document.querySelector(".scene-row.dragging, .drop-before")).toBeNull();
  expect(sent()).toEqual([]);
});
