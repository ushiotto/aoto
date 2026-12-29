// トラックの見出し: 名前がつまみ。どの操作も 1 つの依頼で、終われば、触ったトラックの名前にフォーカスが残る。グループは、中身ごと。
import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { tracksInOrder } from "../logic/trackDrag";
import type { Command, Project } from "../types";
import { answering, external, renderApp, requests, serve } from "./appHarness";
import { down, hold, move, settled, up } from "./chainHarness";
import { bus, clip, project, track, view } from "./fixtures";

vi.mock(import("../api"));

/** 1 Kick、2 Bass (4 の中)、3 Lead、4 Band。 */
const SONG = project({
  tracks: [
    track({ id: 1, name: "Kick", clips: [clip({ id: 50, name: "Riff" })] }),
    track({ id: 2, name: "Bass", output: 4, clips: [null] }),
    track({ id: 3, name: "Lead", clips: [null] }),
    bus("group", { id: 4, name: "Band" }),
  ],
});
const ordered = (order: number[]): Project => tracksInOrder(view({ project: SONG }), order).project;
const AFTER: Partial<Record<Command["type"], Project>> = {
  track_move: ordered([3, 1, 2, 4]),
  track_duplicate: { ...SONG, tracks: SONG.tracks.toSpliced(3, 0, track({ id: 9, name: "Lead", clips: [null] })) },
};

beforeEach(async () => {
  serve(view({ project: SONG }));
  answering((request) => ({
    project: (request.op === "dispatch" ? AFTER[request.command.type] : undefined) ?? SONG,
  }));
  await renderApp();
});

const column = (id: number) => document.querySelector<HTMLElement>(`[data-track="${id}"]`) ?? document.body;
const handle = (id: number) => column(id).querySelector<HTMLElement>(".track-name") ?? document.body;
const focused = () => document.activeElement?.closest<HTMLElement>("[data-track]")?.dataset["track"];
const names = () => Array.from(document.querySelectorAll(".tracks .track-name"), (own) => own.textContent);
const sent = () => requests().flatMap((request) => (request.op === "dispatch" ? [request.command] : []));
const key = async (name: string, held: object = {}) => {
  fireEvent.keyDown(document.activeElement ?? document.body, { key: name, ...held });
  await settled();
};
const laidOut = () => {
  for (const [at, own] of document.querySelectorAll("[data-track]").entries())
    vi.spyOn(own, "getBoundingClientRect").mockReturnValue(new DOMRect(at * 100, 0, 90, 400));
};
const LEAD = { id: 3 };
const CMD = { metaKey: true };

test.each([
  ["⌘←", "ArrowLeft", { type: "track_move", track: LEAD, position: 2 }, "3"],
  ["⌘→", "ArrowRight", { type: "track_move", track: LEAD, position: 4 }, "3"],
  ["⌘D", "d", { type: "track_duplicate", track: LEAD }, "9"],
] as const)("%s on a head sends one command and keeps the focus on what it made", async (_, name, command, at) => {
  handle(3).focus();
  await key(name, CMD);
  expect(sent()).toEqual([command]);
  expect(focused()).toBe(at);
  expect(document.activeElement?.className).toContain("track-name");
});

test("the arrows go from head to head and send nothing", async () => {
  handle(3).focus();
  await key("ArrowRight");
  await key("ArrowRight");
  expect(focused()).toBe("4");
  await key("ArrowLeft");
  expect(focused()).toBe("3");
  expect(sent()).toEqual([]);
});

test("Delete on a head asks for the track, never for the chosen clip, also when pressed twice", async () => {
  fireEvent.click(screen.getByRole("button", { name: "Kick シーン1 Riff" }));
  await settled();
  const before = sent().length;
  handle(4).focus();
  await key("Delete");
  expect(screen.getByRole("alertdialog").textContent).toContain("Remove with 1?");
  await key("Delete");
  await key("d", CMD);
  expect(sent().slice(before)).toEqual([]);
  fireEvent.click(screen.getByRole("button", { name: "Yes" }));
  await settled();
  expect(sent().slice(before)).toEqual([{ type: "track_remove", track: { id: 4 } }]);
});

test("a dragged column shows where it lands, sends once, and stays there until the answer", async () => {
  laidOut();
  down(handle(3), 210, 5);
  expect(focused()).toBe("3");
  move(handle(3), 10, 5);
  expect([1, 3].map((id) => column(id).className)).toEqual(["column drop-before", "column dragging"]);
  const answer = hold();
  up(handle(3), 10, 5);
  expect(names()).toEqual(["Lead", "Kick", "Bass", "Band"]);
  // 列が動くと、ブラウザは、中のフォーカスを外すことがある。
  handle(3).blur();
  await answer();
  expect(sent()).toEqual([{ type: "track_move", track: LEAD, position: 1 }]);
  expect([names(), focused()]).toEqual([["Lead", "Kick", "Bass", "Band"], "3"]);
});

test("a dragged group takes the columns inside along, and past the last one it goes to the end", async () => {
  laidOut();
  down(handle(4), 310, 5);
  move(handle(4), 900, 5);
  expect([2, 4].map((id) => column(id).className)).toEqual(["column dragging", "column dragging drop-after"]);
  up(handle(4), 900, 5);
  await settled();
  expect(sent()).toEqual([{ type: "track_move", track: { id: 4 }, position: 3 }]);
});

test("Escape, a column put back, and tracks that change meanwhile send nothing", async () => {
  laidOut();
  down(handle(3), 210, 5);
  move(handle(3), 10, 5);
  await key("Escape");
  up(handle(3), 10, 5);
  down(handle(3), 210, 5);
  move(handle(3), 10, 5);
  move(handle(3), 215, 5);
  up(handle(3), 215, 5);
  down(handle(3), 210, 5);
  move(handle(3), 10, 5);
  act(() => {
    external({ project: ordered([1, 3, 2, 4]), revision: 1 }, { op: "show" });
  });
  up(handle(3), 10, 5);
  await settled();
  expect(document.querySelector(".column.dragging, .drop-before, .drop-after")).toBeNull();
  expect(sent()).toEqual([]);
});

test("a double click on the name renames and moves nothing", async () => {
  laidOut();
  for (const event of [down, up]) event(handle(3), 210, 5);
  fireEvent.doubleClick(handle(3));
  fireEvent.change(screen.getByRole("textbox", { name: "Lead の新しい名前" }), { target: { value: "Solo" } });
  await key("Enter");
  expect(sent()).toEqual([{ type: "track_rename", track: LEAD, name: "Solo" }]);
});
