// シーンとクリップを、曲の終わりに置くこと。
import { act, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { Project } from "../types";
import { answering, external, renderApp, requests, serve, strictly } from "./appHarness";
import { settled } from "./chainHarness";
import { clip, project, track, view } from "./fixtures";
import { placement } from "./songRoll";

vi.mock(import("../api"));

/** 曲の並び。`end` 拍まで、すき間なく置いてある。 */
const songTo = (end: number, at = end): Project => {
  const { song: _, ...plain } = track({ id: 10, name: "Bass", clips: [clip({ id: 50, name: "Riff" }), null] });
  const placements = end === 0 ? [] : [placement(60, 0, end)];
  return project({ tracks: [{ ...plain, song: { at, list: placements } }] });
};
const sentCommands = () => requests().flatMap((request) => (request.op === "dispatch" ? [request.command] : []));
const starts = () => sentCommands().map((command) => ("start" in command ? command.start : command.type));

/** 置く依頼が通るたびに、曲が 1 小節延びるアプリ。 */
function open(end: number) {
  serve(view({ project: songTo(end) }));
  let now = end;
  answering((_, current) => {
    now += 4;
    return { project: songTo(now), revision: current.revision + 1 };
  });
  return renderApp();
}
const put = () => screen.getByRole("button", { name: "曲の終わりに Intro を置く" });

test("a scene goes to the end of the song, and quick presses line up behind each other", async () => {
  await open(8);
  put().focus();
  act(() => {
    for (let press = 0; press < 3; press += 1) put().click();
  });
  await settled();
  expect(sentCommands()[0]).toEqual({
    type: "arrange_scene",
    scene: { id: 1 },
    start: 8,
    length: null,
    rests: false,
  });
  expect(starts()).toEqual([8, 12, 16]);
  // 置いても、画面もフォーカスも動かない。
  expect(document.activeElement).toBe(put());
  expect(document.querySelector("main.session")).not.toBeNull();
});

test("what another client has put moves the end, and a press that has not seen it cuts nothing", async () => {
  await open(8);
  answering(strictly());
  // 画面にまだ知らせていない: 見ていた曲へのものとして送り、アプリが断る。
  external({ project: songTo(32), revision: 1 }, { op: "show" }, false);
  act(() => {
    put().click();
  });
  await settled();
  expect(requests()[0]).toMatchObject({ expected_revision: 0 });
  act(() => {
    put().click();
  });
  await settled();
  expect(starts()).toEqual([8, 32]);
});

test("a scene without clips cannot be put, and says why without giving up the focus", async () => {
  const user = await open(8);
  const empty = screen.getByRole("button", { name: "曲の終わりに Drop を置く" });
  expect(empty.getAttribute("aria-disabled")).toBe("true");
  expect(empty.title).toBe("このシーンには、クリップがありません");
  await user.click(empty);
  expect([sentCommands(), document.activeElement]).toEqual([[], empty]);
});

test("the open clip goes to the end by its button and by its key", async () => {
  const user = await open(0);
  await user.click(screen.getByText("Riff"));
  await settled();
  const before = sentCommands().length;
  await user.click(screen.getByRole("button", { name: "クリップを曲の終わりに置く" }));
  await settled();
  act(() => {
    document.querySelector<HTMLElement>("main.session")?.focus();
  });
  await user.keyboard("{Meta>}{Shift>}d{/Shift}{/Meta}");
  await settled();
  expect(sentCommands().slice(before)).toMatchObject([
    { type: "arrange_add", track: { id: 10 }, scene: { clip: 50 }, length: null },
    { type: "arrange_add", track: { id: 10 }, scene: { clip: 50 }, length: null },
  ]);
});
