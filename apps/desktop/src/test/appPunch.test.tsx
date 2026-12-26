// パンチの範囲と、録音に使う入力の設定。
import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { answering, audioAsked, external, lastRequest, live, renderApp, requests, sent, serve } from "./appHarness";
import { settled } from "./chainHarness";
import { project, transport, view } from "./fixtures";

vi.mock(import("../api"));

const punched = (enabled: boolean, start = 4, end = 8) =>
  project({ transport: transport({ punch: { enabled, start, end } }) });
const button = (name: string) => screen.getByRole("button", { name });
const box = (name: string) => screen.getByRole("textbox", { name });
const pick = (name: string, value: string) => {
  fireEvent.change(screen.getByRole("combobox", { name }), { target: { value } });
};
const write = async (name: string, text: string) => {
  const field = box(name);
  field.focus();
  fireEvent.change(field, { target: { value: text } });
  fireEvent.keyDown(field, { key: "Enter" });
  await settled();
};

beforeEach(() => {
  serve(view({ project: punched(false) }));
});

test("the punch panel opens in the place of what follows it, and closes on Escape", async () => {
  const user = await renderApp();
  await user.click(button("パンチの範囲"));
  expect(box("パンチの始まり")).toHaveProperty("value", "2:1:000");
  expect(screen.queryByRole("button", { name: "メトロノーム" })).toBeNull();
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("textbox", { name: "パンチの始まり" })).toBeNull();
  expect(button("メトロノーム")).toBeDefined();
  expect(requests()).toEqual([]);
});

test("punch is turned on from what the project is when it is sent, and shows on the closed button too", async () => {
  const user = await renderApp();
  await user.click(button("パンチの範囲"));
  answering({ project: punched(true), revision: 1 });
  await user.click(button("Punch"));
  expect(sent()).toEqual({ type: "punch_set_enabled", enabled: true });
  expect(screen.getByText(live("punch-set-enabled true"))).toBeDefined();
  await user.keyboard("{Escape}");
  expect(button("パンチの範囲").className).toContain("on");
  act(() => {
    external({ project: punched(false) }, { op: "show" });
  });
  expect(button("パンチの範囲").classList.contains("on")).toBe(false);
});

test("only the side that was typed changes, and the other follows the CLI", async () => {
  const user = await renderApp();
  await user.click(button("パンチの範囲"));
  act(() => {
    external({ project: punched(false, 4, 12) }, { op: "show" });
  });
  await write("パンチの始まり", "3:1");
  expect(sent()).toEqual({ type: "punch_set", start: { bar: 3, beat: 1, tick: 0 }, end: 12 });
  await write("パンチの終わり", "nowhere");
  expect(requests()).toHaveLength(1);
});

test("the input is chosen without opening it: the settings go out alone, and nothing is recorded", async () => {
  const user = await renderApp();
  await user.click(button("音声の設定"));
  await user.click(button("Input"));
  pick("入力デバイス", "mock:line");
  await settled();
  expect(lastRequest()).toEqual({ op: "audio_set", input: { device: { id: "mock:line" } } });
  await write("録音のずらし (フレーム)", "-128");
  expect(lastRequest()).toEqual({ op: "audio_set", input: { offset_frames: -128 } });
  expect(screen.getByText("$ aoto --live audio-set --record-offset -128")).toBeDefined();
  await write("録音のずらし (フレーム)", "1.5");
  expect(requests()).toHaveLength(2);
  expect(audioAsked()).toContain("audio_devices");
});
