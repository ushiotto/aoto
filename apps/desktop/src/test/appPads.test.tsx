// ドラムの音源の欄: マス目で選ぶ・聞く・足す・消す・直す。キーだけでも、すべてできる。
import { screen, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { requestToCli } from "../logic/cli";
import type { Pad, Request } from "../types";
import { answering, DOC, renderApp, requests, sent, serve } from "./appHarness";
import { settled } from "./chainHarness";
import { project, view } from "./fixtures";
import { drumTrack, padOn } from "./padFixture";
import { asset } from "./samplerFixture";
import { loaded, samplerApp } from "./samplerHarness";

vi.mock(import("../api"));

const KIT = [
  padOn(1, 36, 40, { name: "Kick" }),
  padOn(2, 38, 41, { name: "Soft", high: 64 }),
  padOn(3, 38, 41, { name: "Hard", low: 65 }),
  padOn(4, 60, null, { name: "Far" }),
];
const NAME = "Drums 1 Source";
const PLAY: Request = { op: "pad_play", track: { id: 10 }, pad: { id: 1 }, velocity: 100, expected_document: DOC };

async function openPads(pads: Pad[] = KIT) {
  const assets = [asset(40, "kick.wav"), asset(41, "snare.wav")];
  serve(view({ project: project({ tracks: [drumTrack(pads)], assets }), samples: [loaded(40), loaded(41)] }));
  answering(samplerApp);
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Drums のデバイスチェーン" }));
  return user;
}
const grid = () => screen.getByRole("listbox", { name: `${NAME} のパッド` });
const cell = (name: string) => within(grid()).getByRole("option", { name });
const chosen = () => within(grid()).getByRole("option", { selected: true }).getAttribute("aria-label");
const field = (name: string) => screen.getByRole("textbox", { name: `${NAME} C1 Kick ${name}` });
const button = (name: RegExp | string) => screen.getByRole("button", { name });

test("choosing a pad, by hand or by key, sends nothing and makes no sound", async () => {
  const user = await openPads();
  await user.click(cell("C1 Kick"));
  expect(chosen()).toBe("C1 Kick");
  await user.keyboard("{ArrowRight}{ArrowRight}");
  expect(chosen()).toBe("D1 Soft、2 枚");
  await user.keyboard("{ArrowUp}{ArrowLeft}{ArrowDown}");
  expect(chosen()).toBe("C#1 空");
  // めくっても、選んでいるのは見えているマス (同じところ)。
  await user.keyboard("{PageUp}");
  expect(chosen()).toBe("F2 空");
  await user.keyboard("{PageDown}{PageDown}{PageUp}");
  expect(chosen()).toBe("C#1 空");
  expect(requests()).toEqual([]);
});

test("the chosen pad is heard by its button and by Enter, one request each, and an empty cell is not", async () => {
  const user = await openPads();
  await user.click(cell("C1 Kick"));
  await user.click(button("▶ 聞く"));
  expect(requests()).toEqual([PLAY]);
  expect(await screen.findByText(`$ ${requestToCli(PLAY)}`)).toBeDefined();
  grid().focus();
  await user.keyboard("{Enter}");
  expect(requests()).toHaveLength(2);
  await user.keyboard("{ArrowRight}{Enter}");
  expect(requests()).toHaveLength(2);
  expect(button("▶ 聞く")).toHaveProperty("disabled", true);
});

test("why a pad is refused is said where every refusal is", async () => {
  const user = await openPads();
  answering({ kind: "audio", message: "そのパッドはミュートされています" });
  await user.click(cell("C1 Kick"));
  await user.keyboard("{Enter}");
  expect(await screen.findByText(/そのパッドはミュートされています/u)).toBeDefined();
});

test("Delete takes the chosen pad, and the focus stays on the grid", async () => {
  const user = await openPads();
  await user.click(cell("C1 Kick"));
  await user.keyboard("{Delete}");
  expect(sent()).toEqual({ type: "pad_remove", track: { id: 10 }, pad: { id: 1 } });
  await settled();
  expect(document.activeElement).toBe(grid());
});

test("an empty cell offers a pad on its note", async () => {
  const user = await openPads();
  await user.click(cell("C#1 空"));
  await user.click(button("＋ C#1 にパッドを足す"));
  expect(sent()).toEqual({ type: "pad_add", track: { id: 10 }, note: 37 });
});

test("pads that share a note by strength are chosen one by one", async () => {
  const user = await openPads();
  await user.click(cell("D1 Soft、2 枚"));
  await user.click(button("強さ 65–127"));
  expect(button("強さ 65–127").getAttribute("aria-pressed")).toBe("true");
  await user.click(button("消す"));
  expect(sent()).toEqual({ type: "pad_remove", track: { id: 10 }, pad: { id: 3 } });
});

test("the name, the note and the strengths are typed, and nonsense is put back", async () => {
  const user = await openPads();
  await user.click(cell("C1 Kick"));
  await user.clear(field("のノート"));
  await user.type(field("のノート"), "200{Enter}");
  expect(requests()).toEqual([]);
  await user.clear(field("の強さの上限"));
  await user.type(field("の強さの上限"), "100{Enter}");
  expect(sent()).toEqual({ type: "pad_set_keys", track: { id: 10 }, pad: { id: 1 }, note: 36, low: 1, high: 100 });
  await settled();
  await user.clear(field("の名前"));
  await user.type(field("の名前"), "Boom{Enter}");
  expect(sent()).toEqual({ type: "pad_rename", track: { id: 10 }, pad: { id: 1 }, name: "Boom" });
});

test("a value and a sound go to the pad, not to the source of the track", async () => {
  const user = await openPads();
  await user.click(cell("C1 Kick"));
  screen.getByRole("slider", { name: `${NAME} C1 Kick Pan` }).focus();
  await user.keyboard("{ArrowRight}");
  expect(sent()).toMatchObject({ type: "device_set_param", device: { pad: { id: 1 } }, param: "pad_pan" });
  await settled();
  await user.click(button(`${NAME} C1 Kick Mute`));
  expect(sent()).toMatchObject({ device: { pad: { id: 1 } }, param: "pad_mute", value: "enabled" });
  await settled();
  await user.click(button("音を選ぶ…"));
  await user.click(button(/snare\.wav/u));
  expect(sent()).toEqual({ type: "pad_set_sample", track: { id: 10 }, pad: { id: 1 }, asset: { id: 41 } });
});

test("pads out of sight are counted, reached by the buttons, and all are cleared at once", async () => {
  const user = await openPads();
  await user.click(button("高いほうの 16 個を見せる (パッド 1 枚)"));
  expect(cell("C3 Far、音なし")).toBeDefined();
  await user.click(button("すべて消す"));
  expect(sent()).toEqual({ type: "pads_clear", track: { id: 10 } });
});
