// トラックの帯の音作りのつまみをたたむ: 低い窓で下の欄が開いているあいだは、はじめからたたむ。選んだら、選んだとおり。
import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { external, renderApp, requests, serve } from "./appHarness";
import { settled } from "./chainHarness";
import { clip, project, track, view } from "./fixtures";
import { lowWindow } from "./lowWindow";

vi.mock(import("../api"));

const song = (riff = true) =>
  project({
    tracks: [track({ clips: [riff ? clip({ name: "Riff" }) : null, null] }), track({ id: 11, name: "Drums" })],
  });
beforeEach(() => {
  serve(view({ project: song() }));
});

const fold = () => screen.getByRole("button", { name: "トラックの音作りのつまみ" });
const shown = () => screen.queryAllByRole("button", { name: /のGainを(上げる|下げる)$/u }).length > 0;
const openRiff = async () => {
  fireEvent.click(screen.getByRole("button", { name: "Bass シーン1 Riff" }));
  await settled();
};
const resize = (low: boolean) => {
  act(() => {
    lowWindow.set(low);
  });
};

test("in a low window the knobs are folded while the lower panel is open, and only then", async () => {
  lowWindow.set(true);
  await renderApp();
  expect(shown()).toBe(true);
  await openRiff();
  expect(shown()).toBe(false);
  expect(fold().getAttribute("aria-expanded")).toBe("false");
  // 欄を開くボタンと、ミキサーは残る。
  expect(screen.getByRole("button", { name: "Bass のデバイスチェーン" })).toBeDefined();
  expect(screen.getByRole("button", { name: "Bass のミュート" })).toBeDefined();
  act(() => {
    external({ project: song(false), revision: 9 }, { op: "show" });
  });
  await settled();
  expect(shown()).toBe(true);
});

test("a tall window folds nothing by itself; making it low does", async () => {
  await renderApp();
  await openRiff();
  expect(shown()).toBe(true);
  resize(true);
  expect(shown()).toBe(false);
  resize(false);
  expect(shown()).toBe(true);
});

test("what was chosen stays, whatever opens and however high the window is; nothing is sent", async () => {
  lowWindow.set(true);
  await renderApp();
  await openRiff();
  const before = requests().length;
  act(() => {
    fold().focus();
  });
  fireEvent.click(fold());
  expect(shown()).toBe(true);
  expect(document.activeElement).toBe(fold());
  resize(false);
  resize(true);
  expect(shown()).toBe(true);
  fireEvent.click(fold());
  resize(false);
  expect(shown()).toBe(false);
  expect(document.activeElement).toBe(fold());
  expect(requests()).toHaveLength(before);
});

test("a knob that is folded away while it has the focus leaves the focus in the grid", async () => {
  await renderApp();
  await openRiff();
  act(() => {
    screen.getByRole("button", { name: "Bass のGainを上げる" }).focus();
  });
  resize(true);
  await settled();
  expect(document.activeElement?.closest("[data-key-area=grid]")).toBeInstanceOf(HTMLElement);
});
