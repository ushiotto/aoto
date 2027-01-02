// トラックの帯の音作りのつまみをたたむ: 低い窓で下の欄が開いているあいだは、はじめからたたむ。選んだら、選んだとおり。
import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { external, renderApp, requests, serve, tellAudio } from "./appHarness";
import { down, move, settled } from "./chainHarness";
import { grip, openClip as openSound } from "./clipHarness";
import { audioStatus, clip, project, track, view } from "./fixtures";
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

test("in a low window the knobs are folded while the settings say why a long sound was silent, and only then", async () => {
  lowWindow.set(true);
  await renderApp();
  fireEvent.click(screen.getByRole("button", { name: "音声の設定" }));
  await settled();
  expect(shown()).toBe(true);
  const tell = async (drive: "gave_up" | "answers", serial: number) => {
    act(() => {
      tellAudio(audioStatus({ serial, long_sounds: { drive, troubles: [] } }));
    });
    await settled();
  };
  await tell("gave_up", 2);
  expect(screen.getByRole("status", { name: "長い音の知らせ" }).childElementCount).toBe(1);
  expect(shown()).toBe(false);
  await tell("answers", 3);
  expect(screen.queryByRole("status", { name: "長い音の知らせ" })).toBeNull();
  expect(shown()).toBe(true);
  await tell("gave_up", 4);
  fireEvent.click(screen.getByRole("button", { name: "音声の設定を閉じる" }));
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

/** 帯の音作りのつまみと選択欄 (たたむと消えるもの)。 */
const knobs = () =>
  Array.from(document.querySelectorAll<HTMLElement>(".strip [data-operation=device_param], .strip select"));

test.each([
  ["button", "Bass のGainを上げる"],
  ["combobox", "Bass の歪みの種類"],
])(
  "a %s that is folded away while it has the focus leaves it on a part of the grid, not on a button",
  async (role, name) => {
    await renderApp();
    await openRiff();
    const knob = screen.getByRole(role, { name });
    act(() => {
      knob.focus();
    });
    resize(true);
    await settled();
    expect(knob.isConnected).toBe(false);
    expect(knobs()).toEqual([]);
    expect(document.activeElement?.matches("[data-key-area=grid], [data-key-area=grid] section")).toBe(true);
  },
);

test("a knob that is folded away while it is held or chosen from sends nothing more, also when it is shown again", async () => {
  await renderApp();
  await openRiff();
  const held = knobs();
  for (const knob of held) fireEvent.pointerDown(knob, { button: 0, pointerId: 1, clientX: 5, clientY: 50 });
  const before = requests().length;
  resize(true);
  for (const target of [...held, window]) {
    fireEvent.pointerMove(target, { pointerId: 1, clientX: 5, clientY: 0 });
    fireEvent.pointerUp(target, { pointerId: 1, clientX: 5, clientY: 0 });
    fireEvent.click(target);
  }
  for (const choice of held.filter((knob) => knob.matches("select")))
    fireEvent.change(choice, { target: { value: "clip" } });
  resize(false);
  fireEvent.pointerMove(window, { pointerId: 1, clientX: 5, clientY: 90 });
  await settled();
  expect(shown()).toBe(true);
  expect(requests()).toHaveLength(before);
});

test("folding the strips does not end the drag of a handle in the panel below", async () => {
  await openSound();
  const start = grip("区間の始点");
  down(start, 0);
  move(start, 30);
  await settled();
  const before = requests().length;
  expect(before).toBeGreaterThan(0);
  resize(true);
  move(start, 60);
  await settled();
  expect(shown()).toBe(false);
  expect(requests()).toHaveLength(before + 1);
});
