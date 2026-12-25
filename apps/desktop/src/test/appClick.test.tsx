// メトロノームの設定の欄: 開け閉め、音量とカウントインの小節数が送る依頼、下の帯の CLI の行、範囲の外の断り。
import { screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { answering, gestureKey, live, renderApp, requests, sent, serve, strictly } from "./appHarness";
import { playhead, project, runtime, transport, view } from "./fixtures";

vi.mock(import("../api"));

/** メトロノームが、この音量・この小節数の文書。 */
const clicking = (level_db: number, count_in_bars: number) =>
  project({ transport: transport({ metronome: { enabled: false, level_db, count_in_bars } }) });

const button = (name: string) => screen.getByRole("button", { name });
const toggle = () => button("メトロノームの設定");
const panel = () => screen.queryByRole("region", { name: "メトロノームの設定" });
const values = () => Array.from(panel()?.querySelectorAll("strong") ?? [], (value) => value.textContent);

async function openPanel() {
  const user = await renderApp();
  await user.click(toggle());
  return user;
}

beforeEach(() => {
  serve(view({ project: clicking(-12, 0) }));
});

test("the panel opens beside the metronome button, in the place of the launch settings, and closes again", async () => {
  const user = await renderApp();
  expect(panel()).toBeNull();
  expect(toggle().getAttribute("aria-expanded")).toBe("false");
  expect(screen.getByRole("combobox", { name: "起動が待つ境界" })).toBeDefined();

  await user.click(toggle());
  expect(toggle().getAttribute("aria-expanded")).toBe("true");
  expect(values()).toEqual(["off", "-12"]);
  expect(screen.queryByRole("combobox", { name: "起動が待つ境界" })).toBeNull();

  await user.keyboard("{Escape}");
  expect(panel()).toBeNull();
  await user.click(toggle());
  await user.click(toggle());
  expect(panel()).toBeNull();
  expect(screen.getByRole("combobox", { name: "起動が待つ境界" })).toBeDefined();
  // 開け閉めするだけでは、何も送らない。
  expect(requests()).toEqual([]);
});

test("the level is stepped by 1 dB from what the project holds, and shows its CLI line", async () => {
  serve(view({ project: clicking(-6.5, 0) }));
  const user = await openPanel();
  expect(values()).toEqual(["off", "-6.5"]);
  await user.click(button("メトロノームの音量を上げる"));
  expect(sent()).toEqual({ type: "metronome_set_level", db: -5.5 });
  expect(await screen.findByText(`${live("metronome-set-level", 0, "click:0")} -- -5.5`)).toBeDefined();
  await user.click(button("メトロノームの音量を下げる"));
  expect(sent()).toEqual({ type: "metronome_set_level", db: -7.5 });
});

test("steps of the level in quick succession are one undo step", async () => {
  answering(strictly());
  const user = await openPanel();
  await user.click(button("メトロノームの音量を下げる"));
  const first = gestureKey();
  await user.click(button("メトロノームの音量を下げる"));
  expect(requests()).toHaveLength(2);
  expect(first).toBe("click:0");
  expect(gestureKey()).toBe(first);
});

test("the count-in is stepped by one bar, one undo step each, and shows its CLI line", async () => {
  serve(view({ project: clicking(-12, 2) }));
  const user = await openPanel();
  expect(values()).toEqual(["2", "-12"]);
  await user.click(button("カウントインの小節数を上げる"));
  expect(sent()).toEqual({ type: "count_in_set", bars: 3 });
  expect(gestureKey()).toBeUndefined();
  expect(await screen.findByText(live("count-in-set 3"))).toBeDefined();
  await user.click(button("カウントインの小節数を下げる"));
  expect(sent()).toEqual({ type: "count_in_set", bars: 1 });
});

test("a value outside the range is sent, and what the app says about it is shown", async () => {
  serve(view({ project: clicking(6, 4) }));
  const user = await openPanel();
  const refusal = "the count-in is at most 4 bars (0 turns it off)";
  answering({ kind: "rejected", message: refusal });
  await user.click(button("カウントインの小節数を上げる"));
  expect(sent()).toEqual({ type: "count_in_set", bars: 5 });
  expect(await within(screen.getByRole("contentinfo")).findByText(refusal)).toBeDefined();
  await user.click(button("メトロノームの音量を上げる"));
  expect(sent()).toEqual({ type: "metronome_set_level", db: 7 });
  // 断られたので、値は元のまま。
  expect(values()).toEqual(["4", "6"]);
});

test("while the count-in is counting, the position in the bar says so", async () => {
  const counting = { ...runtime(), transport: { ...runtime().transport, playing: true, starts: 1, counted_in: true } };
  serve(
    view({ project: clicking(-12, 1), runtime: counting, playhead: playhead({ rolling: false, count_in_left: 3 }) }),
  );
  await renderApp();
  expect(screen.getByLabelText("再生位置").textContent).toBe("count 1:1:000");
});
