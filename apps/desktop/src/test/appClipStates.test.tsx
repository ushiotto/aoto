// オーディオクリップの音の状態と、設定のとおりには鳴らないこと、波形の絵の尋ね方。
import { screen, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import * as api from "../api";
import { down, move, settled, up } from "./chainHarness";
import { BREAK } from "./clipFixtures";
import { changed, commandsSent, face, grip, openClip, PAD, picker, slot, song, states } from "./clipHarness";

vi.mock(import("../api"));

const AT = { track: { id: 90 }, scene: { clip: 51 } };
const outlines = () =>
  vi.mocked(api.execute).mock.calls.flatMap(([request]) => (request.op === "sample_outline" ? [request.asset] : []));

test.each([
  ["missing", "見つからない", ["探す…", "足りないファイル…"]],
  ["damaged", "取り込んだときと違う", ["探す…", "確かめ直す"]],
  ["over_budget", "上限を超える", []],
  ["loading", "読み込んでいます", []],
] as const)("a %s sound says so in the clip panel and offers what helps", async (state, words, buttons) => {
  await openClip({ samples: states(state) });
  expect(face().getByRole("status").textContent).toContain(words);
  for (const name of buttons) expect(face().getByRole("button", { name })).toBeDefined();
  expect(face().queryByRole("button", { name: "別の音を選ぶ…" })).toBeNull();
  // 絵はまだ無いが、区間は動かせる。
  expect(outlines()).toEqual([]);
  expect(grip("区間の始点")).toBeDefined();
});

test("a region outside a shorter file, and a clip that is cut, say so and how to mend it", async () => {
  await openClip({ project: song({ region: { start: 50_000, end: 60_000 } }) });
  expect(face().getByText(/区間の終点と始点を、置き直して/u)).toBeDefined();
  expect(slot(1).querySelector(".slot-wave")).toBeNull();
  const end = grip("区間の始点");
  down(end, 300);
  move(end, 150);
  up(end, 150);
  await settled();
  expect(commandsSent()).toEqual([{ type: "clip_set_region", ...AT, start: 24_000, end: 48_000 }]);
  changed(5, { project: { ...song(), tempo: 300 } });
  expect(face().getByText(/4 拍で切れます.*5 拍/u)).toBeDefined();
});

test("every content is asked for once, whichever slots and panels show it, and never carried by a change", async () => {
  const user = await openClip();
  // 開いたときに 1 度尋ねてある (openClip が数え直した)。スロットと欄は、同じ絵を使う。
  expect(slot(1).querySelector(".slot-wave path")?.getAttribute("d")).toMatch(/^M/u);
  expect(face().getByRole("figure").querySelector(".wave-shape")?.getAttribute("d")).toMatch(/^M/u);
  expect(outlines()).toEqual([]);
  screen.getByRole("main").focus();
  await user.keyboard("{ArrowDown}");
  await user.click(picker().getByRole("button", { name: /copy\.wav/u }));
  await settled();
  // 名前と番号の違う、同じ中身。
  expect(slot(2).querySelector(".slot-wave")).not.toBeNull();
  expect(outlines()).toEqual([]);
  changed(9, { project: { ...song(), assets: [{ ...BREAK, source: PAD.source }] } });
  await settled();
  expect(outlines()).toEqual([{ id: 70 }]);
});

test("when the panel with the focus goes away, the focus stays on the screen; elsewhere it is left alone", async () => {
  await openClip();
  grip("鳴り始め").focus();
  changed(1, { project: song({}, null) });
  await settled();
  expect(document.activeElement).toBe(screen.getByRole("region", { name: "Loops シーン1 に置く音" }));
  // 替わりの欄も無ければ、キーの効かない区画に (マス目に移すと、次の Delete が、選んでいるクリップを消す)。
  changed(2, { project: { ...song(), tracks: [] } });
  await settled();
  expect(document.activeElement).not.toBe(document.body);
  expect(document.activeElement?.closest("[data-key-area]")).toBeNull();
  changed(3, { project: song() });
  const add = screen.getByRole("button", { name: "+ Audio" });
  add.focus();
  changed(4, { project: song({}, null) });
  await settled();
  expect(document.activeElement).toBe(add);
  // どこにもフォーカスが無いときも、欄は奪わない。
  add.blur();
  await settled();
  changed(5, { project: song() });
  await settled();
  expect(document.activeElement).toBe(document.body);
});

test("fades that cover the same part, longer than the region, are drawn once each and read within their range", async () => {
  const error = vi.spyOn(console, "error");
  await openClip({ project: song({ region: { start: 0, end: 60_000 }, fade_in_ms: 2000, fade_out_ms: 2000 }) });
  expect(error).not.toHaveBeenCalled();
  for (const handle of within(face().getByRole("figure")).getAllByRole("slider")) {
    const number = (name: string) => Number(handle.getAttribute(name));
    expect(number("aria-valuenow")).toBeLessThanOrEqual(number("aria-valuemax"));
  }
});
