// 並びの届かなかったパッド: 分かるまで、マス目は前のまま残り (選んだマスも、フォーカスも、打ちかけも)、空とは言わず、何も送らない。
import { screen, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { Pad } from "../types";
import { renderApp, requests, sent, serve } from "./appHarness";
import { project, view } from "./fixtures";
import { loseLists } from "./lostLists";
import { drumTrack, padOn } from "./padFixture";

vi.mock(import("../api"));

const songOf = (pads: Pad[]) => project({ tracks: [drumTrack(pads)] });
const KICK = padOn(1, 36, null, { name: "Kick" });
const grid = () => screen.getByRole("listbox", { name: "Drums 1 Source のパッド" });
const names = () =>
  within(grid())
    .getAllByRole("option")
    .map((cell) => cell.getAttribute("aria-label"))
    .filter((name) => name?.endsWith("空") === false);
const kit = () => screen.getByRole("region", { name: "Drums 1 Source のキット" });
const nameField = () => screen.getByRole("textbox", { name: /の名前$/u });

async function openKit() {
  serve(view({ project: songOf([KICK]) }));
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Drums のデバイスチェーン" }));
  await user.click(within(grid()).getByRole("option", { name: /^C1 Kick/u }));
  return user;
}

test("the grid stays as it was drawn, with the focus, and sends nothing until the pads are known", async () => {
  const user = await openKit();
  const before = grid();
  expect(document.activeElement).toBe(before);
  const deliver = await loseLists(songOf([KICK, padOn(2, 38, null, { name: "Snare" })]));
  expect([grid(), document.activeElement]).toEqual([before, before]);
  expect(names()).toEqual(["C1 Kick、音なし"]);
  expect(kit().getAttribute("aria-busy")).toBe("true");
  await user.keyboard("{Delete}");
  await user.click(screen.getByRole("button", { name: "すべて消す" }));
  expect(requests()).toEqual([]);
  expect(document.body.textContent).toContain("ここのパッドを、まだ読んでいます。何もしていません");
  expect(document.body.textContent).not.toContain("もう無いか");
  await deliver();
  expect(requests()).toEqual([]);
  expect(names()).toEqual(["C1 Kick、音なし", "D1 Snare、音なし"]);
  expect(kit().getAttribute("aria-busy")).toBe("false");
  grid().focus();
  await user.keyboard("{Delete}");
  expect(sent()).toEqual({ type: "pad_remove", track: { id: 10 }, pad: { id: 1 } });
});

test("a name that is being typed is still there when the pads are known, and is sent then", async () => {
  const user = await openKit();
  const field = nameField();
  await user.clear(field);
  await user.type(field, "Boom");
  const deliver = await loseLists(songOf([KICK, padOn(2, 38, null)]));
  expect([nameField(), document.activeElement]).toEqual([field, field]);
  await user.keyboard("{Enter}");
  expect(requests()).toEqual([]);
  await user.clear(field);
  await user.type(field, "Boom");
  await deliver();
  expect([nameField(), field.getAttribute("value")]).toEqual([field, "Boom"]);
  await user.keyboard("{Enter}");
  expect(sent()).toEqual({ type: "pad_rename", track: { id: 10 }, pad: { id: 1 }, name: "Boom" });
});

test("a kit that is opened before its pads are known says that it reads them, not that it is empty", async () => {
  serve(view({ project: songOf([KICK]) }));
  const user = await renderApp();
  const deliver = await loseLists(songOf([KICK, padOn(2, 38, null)]));
  await user.click(screen.getByRole("button", { name: "Drums のデバイスチェーン" }));
  expect(screen.queryByRole("listbox", { name: /のパッド$/u })).toBeNull();
  expect(screen.getByText("パッドを読んでいます…")).toBeDefined();
  await deliver();
  expect(names()).toHaveLength(2);
});
