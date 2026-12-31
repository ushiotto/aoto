// オーディオクリップを切り分ける段: 切れ目はアプリが答え、手で足す・動かす・消すのは画面だけ。切り分けるまで、何も変えない。
import { screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { holdNextAnswer } from "./appHarness";
import { advance } from "./appRole";
import { down, move, settled, up } from "./chainHarness";
import { tellSamples } from "./sampleNews";
import { changed, commandsSent, song, states } from "./clipHarness";
import {
  answeringTo,
  click,
  cutButton,
  every,
  HITS,
  key,
  lines,
  openSlices,
  pressAt,
  reading,
  reportOf,
  said,
  slicesSent,
  strip,
} from "./sliceScene";

vi.mock(import("../api"));

const news = () => screen.queryByRole("region", { name: "クリップの切り分け" });
const door = () => screen.getByRole("button", { name: "スライス" });

test("opening asks for the hits and draws them, and nothing but questions is sent before the cut", async () => {
  await openSlices();
  expect(slicesSent()).toEqual([{ by: { type: "hits" }, dry: true }]);
  expect(lines()).toEqual([0, ...HITS]);
  expect(screen.queryByRole("listbox", { name: "ワープのマーカー" })).toBeNull();
  await every("0.5");
  expect(lines()).toEqual([0, 12_000, 24_000, 36_000]);
  await pressAt(200);
  await key("ArrowRight");
  await key("Delete");
  expect(slicesSent().every(({ dry }) => dry)).toBe(true);
  expect(commandsSent()).toEqual([]);
});

test("lines left as they were drawn are cut the way they were asked for, and touched ones by their frames", async () => {
  await openSlices();
  await click("切り分ける");
  expect(slicesSent().at(-1)).toEqual({ by: { type: "hits" }, dry: false });
});

test("a line added, moved and removed by hand is cut where it is shown", async () => {
  await openSlices();
  await every("1");
  await pressAt(100, { metaKey: true });
  expect(reading()).toBe("2 枚め · 208.3 ms から、長さ 291.7 ms");
  await key("ArrowRight");
  await key("ArrowLeft", { shiftKey: true });
  expect(lines()).toEqual([0, 10_432, 24_000]);
  await key("ArrowRight", { metaKey: true });
  await key("ArrowRight", { altKey: true });
  expect(lines()).toEqual([0, 10_432, 30_000]);
  await key("ArrowLeft", { metaKey: true });
  await key("Delete");
  expect(document.activeElement).toBe(strip());
  await click("切り分ける");
  expect(slicesSent().at(-1)).toEqual({ by: { type: "at", frames: [30_000] }, dry: false });
});

test("a drag moves a line on the screen only, snaps to a hit, and does not pass its neighbour", async () => {
  await openSlices();
  await every("1");
  down(strip(), 240);
  move(strip(), 297);
  expect(reading()).toBe("625 ms に (打音の頭) · 離すと確定");
  up(strip(), 297);
  expect(lines()).toEqual([0, 30_000]);
  await pressAt(400, { metaKey: true });
  down(strip(), 300);
  move(strip(), 460);
  up(strip(), 460);
  expect(lines()).toEqual([0, 39_999, 40_000]);
  down(strip(), 0);
  move(strip(), 60);
  up(strip(), 60);
  expect(lines(), "鳴り始めは、動かない").toEqual([0, 39_999, 40_000]);
});

test("the cut selects the new track, says that the sound doubles, and mutes the original only when asked", async () => {
  await openSlices();
  await click("切り分ける");
  expect(document.activeElement).toBe(document.querySelector('[data-slot="95/1"]'));
  expect(news()?.textContent).toContain("Break slices を作りました · 4 枚");
  expect(news()?.textContent).toContain("Loops も一緒に鳴って、2 重に聞こえます");
  expect(commandsSent()).toEqual([]);
  await click("もとをミュート");
  expect(commandsSent()).toEqual([{ type: "track_set_mute", track: { id: 90 }, muted: true }]);
  await click("切り分けの結果を片づける");
  expect(news()).toBeNull();
});

test("the news go away with the track", async () => {
  await openSlices();
  await click("切り分ける");
  expect(news()).not.toBeNull();
  changed(5, { project: song() });
  expect(news()).toBeNull();
});

test("a refusal is said in the row, and the lines stay", async () => {
  await openSlices();
  await pressAt(200);
  answeringTo("cut", { kind: "rejected", message: "the clip has a fade" });
  await click("切り分ける");
  expect(said()).toContain("the clip has a fade");
  expect(lines()).toEqual([0, 6000, 20_000, 30_000, 42_000]);
  await key("ArrowRight");
  expect(said(), "触ったら、消える").toBeNull();
});

test("more slices than pads are drawn, but cannot be cut until there are few enough", async () => {
  await openSlices();
  const frames = Array.from({ length: 65 }, (_, line) => line * 700);
  answeringTo("dry", ({ project }) => ({
    sliced: reportOf({ by: { type: "at", frames }, dry_run: true }, project),
  }));
  await every("0.25");
  expect(lines()).toHaveLength(65);
  expect(cutButton().disabled).toBe(true);
  expect(document.querySelector(".slice-bar")?.textContent).toContain("65 枚。64 枚までなので、1 本消すか、拍を広く");
  await key("ArrowLeft", { metaKey: true });
  await key("Delete");
  expect([lines().length, cutButton().disabled]).toEqual([64, false]);
});

test("without the sound loaded the hits are off, and beats and lines by hand still work", async () => {
  await openSlices({ samples: states("loading") });
  expect(slicesSent()).toEqual([{ by: { type: "at", frames: [0] }, dry: true }]);
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "打音" }).disabled).toBe(true);
  await pressAt(100);
  expect(lines()).toEqual([0, 10_000]);
  tellSamples(states());
  await click("打音");
  expect(lines()).toEqual([0, ...HITS]);
});

test("a sound without hits still gives the lines to start from", async () => {
  const user = await openSlices();
  await user.keyboard("{Escape}");
  changed(1, { project: song({ start: 100 }) });
  answeringTo("hits", { kind: "rejected", message: "no hits were found" });
  await click("スライス");
  expect(said()).toContain("no hits were found");
  expect(lines()[0]).toBe(0);
});

test("lines moved by hand are kept while the row is closed, and Escape gives the focus back to its button", async () => {
  const user = await openSlices();
  await pressAt(200);
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("listbox", { name: "切れ目" })).toBeNull();
  expect(door().getAttribute("aria-pressed")).toBe("false");
  const before = slicesSent().length;
  await click("スライス");
  expect(lines()).toEqual([0, 6000, 20_000, 30_000, 42_000]);
  expect(slicesSent()).toHaveLength(before);
  await key("ArrowRight", { metaKey: true });
  await user.keyboard("{Escape}");
  expect(document.activeElement).toBe(door());
});

test("lines are dropped when the clip changes, with a word, and a change of the volume leaves them", async () => {
  await openSlices();
  await pressAt(200);
  changed(1, { project: song({ gain_db: -3 }) });
  await settled();
  expect(lines()).toHaveLength(5);
  changed(2, { project: song({ region: { start: 0, end: 40_000 } }) });
  await settled();
  expect(lines()).toEqual([]);
  expect(said()).toContain("クリップが変わったので");
  expect(cutButton().disabled).toBe(true);
  changed(3, { project: song() });
  await settled();
  expect(lines(), "戻っても、続きにしない").toEqual([]);
});

test("an answer overtaken by a newer question or by the hand is not drawn", async () => {
  await openSlices();
  const deliver = holdNextAnswer();
  await every("1");
  await pressAt(200);
  deliver();
  await settled();
  expect(lines()).toEqual([0, 6000, 20_000, 30_000, 42_000]);
});

test("a clip changed by others, before the window heard of it, is not cut", async () => {
  await openSlices();
  const { length } = slicesSent();
  advance({ project: song({ region: { start: 0, end: 40_000 } }), revision: 1 });
  await click("切り分ける");
  expect(slicesSent()).toHaveLength(length);
  expect(said()).toContain("クリップが変わったので");
  expect(commandsSent()).toEqual([]);
});
