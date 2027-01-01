// 広い窓では、音を探す欄とトラックの欄が並ぶ。狭い窓では、いままでどおり、どちらか 1 つ。狭くしても、フォーカスは行き先を失わない。
import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { renderApp, requests, serve } from "./appHarness";
import { settled } from "./chainHarness";
import { project, view } from "./fixtures";
import { carrySound, soundRowOf } from "./foundCarry";
import { list } from "./hearScene";
import { changed } from "./moveHarness";
import { openSounds } from "./soundScene";
import { button, imports, openBoth, panes, press, WAVES, WIDE_SONG, widen } from "./wideScene";

vi.mock(import("../api"));

const sounds = () => screen.queryByRole("region", { name: "音を探す" });
const chain = () => screen.queryByRole("region", { name: "デバイスチェーン" });

beforeEach(() => {
  serve(view({ project: WIDE_SONG }));
});

test("from the limit on both are open, the sounds on the left, and each is opened and closed by itself", async () => {
  await openBoth();
  expect(panes()).toEqual(["音を探す", "デバイスチェーン"]);
  const [first, second] = [sounds(), chain()];
  // もう片方は、作り直されない: 開いているデバイスも、選んだ音も残る。
  await press("トラックの欄を閉じる");
  expect(panes()).toEqual(["音を探す"]);
  expect(sounds()).toBe(first);
  await press("Kit のデバイスチェーン");
  expect(sounds()).toBe(first);
  const again = chain();
  expect(again).not.toBe(second);
  await press("音を探す");
  expect(panes()).toEqual(["デバイスチェーン"]);
  expect(chain()).toBe(again);
  await press("音を探す");
  expect(panes()).toEqual(["音を探す", "デバイスチェーン"]);
  expect(requests().filter(({ op }) => op === "dispatch")).toEqual([]);
});

test("one pixel below the limit each takes the place of the other, as ever", async () => {
  widen(false);
  await renderApp();
  await press("Kit のデバイスチェーン");
  await openSounds();
  expect(panes()).toEqual(["音を探す"]);
  await press("Kit のデバイスチェーン");
  expect(panes()).toEqual(["デバイスチェーン"]);
});

test("Escape closes the sounds and gives the focus back to their button; the chain stays", async () => {
  await openBoth();
  act(() => {
    list().focus();
  });
  fireEvent.keyDown(list(), { key: "Escape" });
  await settled();
  expect(panes()).toEqual(["デバイスチェーン"]);
  expect(document.activeElement).toBe(button("音を探す"));
});

test.each([
  ["the sounds", "音を探す", () => list()],
  ["the chain", "デバイスチェーン", () => button("Kit 1 Source")],
])("a window that gets narrow keeps %s with the focus, and the focus where it is", async (_, name, find) => {
  await openBoth();
  const focused = find();
  act(() => {
    focused.focus();
  });
  widen(false);
  await settled();
  expect(panes()).toEqual([name]);
  expect(document.activeElement).toBe(focused);
  // ほんとうに閉じた: 広げても、ひとりでには出ない。
  widen(true);
  await settled();
  expect(panes()).toEqual([name]);
  expect(document.activeElement).toBe(focused);
});

test("with the focus elsewhere the one opened last stays, unless its track is gone", async () => {
  await openBoth();
  act(() => {
    screen.getByRole("main").focus();
  });
  widen(false);
  expect(panes()).toEqual(["音を探す"]);
  widen(true);
  await press("Kit のデバイスチェーン");
  act(() => {
    screen.getByRole("main").focus();
  });
  changed(1, { project: project({ tracks: [WAVES] }) });
  expect(panes()).toEqual(["音を探す"]);
  widen(false);
  expect(panes(), "出ていない欄のために、出ている欄を閉じない").toEqual(["音を探す"]);
  expect(document.activeElement).toBe(screen.getByRole("main"));
});

test("a sound that is carried while the window gets narrow is still carried, and lands", async () => {
  await openBoth();
  act(() => {
    list().focus();
  });
  const letGo = carrySound(/Snare/u, "Kit シーン1");
  widen(false);
  expect(soundRowOf(/Snare/u).classList.contains("carrying")).toBe(true);
  letGo();
  await settled();
  expect(imports()).toEqual([{ type: "sampler", track: { id: 10 } }]);
});
