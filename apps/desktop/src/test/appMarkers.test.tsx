// ワープのマーカーの帯: 押すと足し、選んだものは、見ていたマーカーにだけ届く。キーボードだけでも使える。
import { act, fireEvent } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { WarpMarker } from "../types";
import { answering } from "./appHarness";
import { hold, settled } from "./chainHarness";
import { changed, commandsSent, face, openClip, song, warped } from "./clipHarness";
import { button, press, reading, REFS, strip, WARPED } from "./warpHarness";

vi.mock(import("../api"));

const marked = (markers: readonly WarpMarker[]) => song({ warp: { ...warped(), markers: [...markers] } });

test("pressing the strip adds a marker there and chooses it; pressing a marker only chooses it", async () => {
  await openClip({ project: WARPED });
  expect(reading()).toBe("マーカー 3 個 (帯を押すと足す)");
  await press(120);
  expect(commandsSent()).toEqual([{ type: "warp_marker_add", ...REFS, frame: 12_000, beat: null }]);
  expect(reading()).toBe("マーカー 2 / 4 · 音の 250 ms");
  await press(243);
  expect(reading()).toBe("マーカー 3 / 4 · 音の 500 ms");
  expect(commandsSent()).toHaveLength(1);
});

test("a second press before the answer adds a second marker, and the last one is chosen", async () => {
  await openClip({ project: WARPED });
  const release = hold();
  for (const x of [120, 360]) fireEvent.pointerDown(strip(), { clientX: x, button: 0 });
  await release();
  expect(commandsSent()).toHaveLength(2);
  expect(reading()).toBe("マーカー 4 / 5 · 音の 750 ms");
});

test("the right button of the mouse adds nothing", async () => {
  await openClip({ project: WARPED });
  fireEvent.pointerDown(strip(), { clientX: 120, button: 2 });
  await settled();
  expect(commandsSent()).toEqual([]);
});

test("a marker that was refused is not waited for", async () => {
  await openClip({ project: WARPED });
  answering(() => ({ kind: "rejected", message: "too close" }));
  await press(120);
  changed(1, {
    project: song({
      warp: {
        ...warped(),
        markers: [
          { frame: 0, beat: 0 },
          { frame: 12_000, beat: 1 },
        ],
      },
    }),
  });
  expect(reading()).toBe("マーカー 2 個 (帯を押すと足す)");
});

test("the keyboard alone chooses, types a beat and removes, and keeps its place", async () => {
  const user = await openClip({ project: WARPED });
  act(() => {
    strip().focus();
  });
  await user.keyboard("{Meta>}{ArrowRight}{ArrowRight}{/Meta}");
  expect(reading()).toBe("マーカー 2 / 3 · 音の 500 ms");
  expect(document.querySelector(".marker.chosen")?.getAttribute("aria-label")).toBe("1 拍目、500 ms");
  await user.keyboard("{Enter}");
  await user.keyboard("0.75{Enter}");
  await settled();
  expect(document.activeElement).toBe(strip());
  expect(reading()).toBe("マーカー 2 / 3 · 音の 500 ms");
  expect(button("選んだマーカーの拍を打ち込む").textContent).toBe("0.75 拍目");
  await user.keyboard("{Meta>}{ArrowLeft}{ArrowRight}{/Meta}{Delete}");
  await settled();
  expect(document.activeElement).toBe(strip());
  expect(commandsSent()).toEqual([
    { type: "warp_marker_move", ...REFS, marker: 2, frame: 24_000, beat: 0.75 },
    { type: "warp_marker_remove", ...REFS, marker: 2 },
  ]);
  expect(reading()).toBe("マーカー 2 個 (帯を押すと足す)");
  await user.keyboard("{Delete}");
  await settled();
  expect(commandsSent()).toHaveLength(2);
});

test("Escape leaves the beat as it was and goes back to the strip", async () => {
  const user = await openClip({ project: WARPED });
  await press(0);
  await user.click(button("選んだマーカーの拍を打ち込む"));
  await user.keyboard("3{Escape}");
  await settled();
  expect(document.activeElement).toBe(strip());
  expect(commandsSent()).toEqual([]);
});

test("the buttons add after the chosen marker and remove it, but never below two", async () => {
  const user = await openClip({ project: WARPED });
  await press(240);
  await user.click(button("＋ マーカー"));
  await settled();
  expect(reading()).toBe("マーカー 3 / 4 · 音の 750 ms");
  await user.click(button("× マーカー"));
  await settled();
  expect(commandsSent()).toEqual([
    { type: "warp_marker_add", ...REFS, frame: 36_000, beat: null },
    { type: "warp_marker_remove", ...REFS, marker: 3 },
  ]);
  await press(240);
  await user.click(button("× マーカー"));
  await settled();
  await press(480);
  expect(button("× マーカー").disabled).toBe(true);
  expect(button("× マーカー").title).toContain("2 つより少なく");
});

test("a chosen marker is let go when it is removed elsewhere, and stays so when it comes back", async () => {
  await openClip({ project: WARPED });
  await press(240);
  const without = { ...warped(), markers: warped().markers.toSpliced(1, 1) };
  changed(1, { project: song({ warp: without }) });
  changed(2, { project: WARPED });
  expect(reading()).toBe("マーカー 3 個 (帯を押すと足す)");
});

test("a beat being typed ends when the beat changes, and so does the choice", async () => {
  const user = await openClip({ project: WARPED });
  await press(240);
  await user.click(button("選んだマーカーの拍を打ち込む"));
  await user.keyboard("0.5");
  changed(1, { project: marked(warped().markers.with(1, { frame: 24_000, beat: 1.25 })) });
  expect(face().queryByRole("textbox", { name: "選んだマーカーの新しい拍" })).toBeNull();
  expect(reading()).toBe("マーカー 3 個 (帯を押すと足す)");
  await user.keyboard("{Enter}");
  await settled();
  expect(commandsSent()).toEqual([]);
});

test("a beat that was refused leaves the marker chosen as it is", async () => {
  const user = await openClip({ project: WARPED });
  await press(240);
  answering(() => ({ kind: "rejected", message: "too fast" }));
  await user.click(button("選んだマーカーの拍を打ち込む"));
  await user.keyboard("1.9{Enter}");
  await settled();
  expect(reading()).toBe("マーカー 2 / 3 · 音の 500 ms");
  // 断られたあとは、よそから同じ拍になっても、自分の操作の結果ではない。
  changed(1, { project: marked(warped().markers.with(1, { frame: 24_000, beat: 1.9 })) });
  expect(reading()).toBe("マーカー 3 個 (帯を押すと足す)");
});

test("Delete does not reach another marker that has the beat of the one removed elsewhere", async () => {
  const four = [{ frame: 0, beat: 0 }, { frame: 12_000, beat: 0.5 }, ...warped().markers.slice(1)];
  const user = await openClip({ project: marked(four) });
  await press(240);
  expect(reading()).toBe("マーカー 3 / 4 · 音の 500 ms");
  const rest = four.toSpliced(2, 1).map(({ frame, beat }) => ({ frame, beat: beat * 2 }));
  changed(1, { project: marked(rest) });
  act(() => {
    strip().focus();
  });
  await user.keyboard("{Delete}");
  await settled();
  expect(commandsSent()).toEqual([]);
});

test("with no marker inside the file there is nothing to choose, and nothing to remove", async () => {
  const past = [60_000, 84_000, 108_000].map((frame, beat) => ({ frame, beat }));
  const user = await openClip({ project: marked(past) });
  act(() => {
    strip().focus();
  });
  await user.keyboard("{Meta>}{ArrowRight}{ArrowLeft}{/Meta}{Delete}");
  await settled();
  expect(commandsSent()).toEqual([]);
  expect(face().queryByRole("button", { name: "× マーカー" })).toBeNull();
});
