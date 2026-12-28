// マーカーの操作に、待っている答え・断り・ほかからの変更・帯の幅の変化が重なったとき。見ていたものと違えば、送らない。
import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { View, WarpMarker } from "../types";
import { answering } from "./appHarness";
import { down, hold, move, settled, up } from "./chainHarness";
import { changed, clipApp, commandsSent, openClip, song, warped } from "./clipHarness";
import { button, press, reading, REFS, strip, WARPED } from "./warpHarness";

vi.mock(import("../api"));

const marked = (markers: readonly WarpMarker[]) => song({ warp: { ...warped(), markers: [...markers] } });
const moved = (frame: number, beat = 1) => ({ type: "warp_marker_move", ...REFS, marker: 2, frame, beat });
const added = (frame: number) => ({ type: "warp_marker_add", ...REFS, frame, beat: null });
const DROPPED = /ドラッグは送っていません/u;

/** 真ん中のマーカーを選んで、帯にフォーカスを置く。 */
async function choose() {
  const user = await openClip({ project: WARPED });
  await press(240);
  act(() => {
    strip().focus();
  });
  return user;
}
const drag = (from: number, to: number) => {
  down(strip(), from);
  move(strip(), to);
  up(strip(), to);
};

test("a drag waiting behind a new beat is dropped: it would write the old beat back", async () => {
  const user = await choose();
  await user.click(button("選んだマーカーの拍を打ち込む"));
  const release = hold();
  await user.keyboard("1.25{Enter}");
  drag(240, 280);
  await release();
  expect(commandsSent()).toEqual([moved(24_000, 1.25)]);
  expect(screen.getByText(DROPPED)).not.toBeNull();
  // 次に帯を触れば、知らせは消える。
  await press(240);
  expect(screen.queryByText(DROPPED)).toBeNull();
});

test("a drag waiting behind a new neighbour does not jump over it", async () => {
  await choose();
  const release = hold();
  await press(360);
  drag(240, 400);
  await release();
  expect(commandsSent()).toEqual([added(36_000)]);
  expect(screen.getByText(DROPPED)).not.toBeNull();
});

test("nothing is moved after warp was turned off", async () => {
  const user = await choose();
  const release = hold();
  await user.click(screen.getByRole("button", { name: /^ワープ/u }));
  drag(240, 280);
  act(() => {
    strip().focus();
  });
  await user.keyboard("{ArrowRight}{Delete}");
  await release();
  expect(commandsSent().map(({ type }) => type)).toEqual(["clip_set_warp"]);
});

test("a drag that the app refused does not claim that it was not sent", async () => {
  await choose();
  answering(() => ({ kind: "rejected", message: "no" }));
  drag(240, 280);
  await settled();
  expect(commandsSent()).toEqual([moved(28_000)]);
  expect(screen.queryByText(DROPPED)).toBeNull();
});

test("a drag done twice while the first is on its way moves the marker once: its old place is empty, and a press there adds", async () => {
  await choose();
  const release = hold();
  drag(240, 280);
  drag(240, 280);
  await release();
  expect(commandsSent()).toEqual([moved(28_000), added(24_000)]);
});

test("a beat typed behind a step keeps the place the step went to", async () => {
  const user = await choose();
  const release = hold();
  await user.keyboard("{ArrowRight}{Enter}");
  await user.keyboard("1.25{Enter}");
  await release();
  expect(commandsSent()).toEqual([moved(24_480), moved(24_480, 1.25)]);
});

test("a marker put by others where a step was refused is not the chosen one", async () => {
  const user = await choose();
  answering(() => ({ kind: "rejected", message: "no" }));
  await user.keyboard("{ArrowRight}");
  await settled();
  expect(reading()).toBe("マーカー 2 / 3 · 音の 500 ms");
  answering(clipApp());
  changed(1, { project: marked(warped().markers.with(1, { frame: 24_480, beat: 1 })) });
  expect(reading()).toBe("マーカー 3 個 (帯を押すと足す)");
  await user.keyboard("{Delete}");
  await settled();
  expect(commandsSent()).toEqual([moved(24_480)]);
});

test("a marker put by others where an add was refused is not chosen", async () => {
  await openClip({ project: WARPED });
  const release = hold();
  answering((_, current: View) => ({ kind: "stale", message: `revision is ${current.revision}` }));
  await press(120);
  changed(1, { project: marked(warped().markers.toSpliced(1, 0, { frame: 12_000, beat: 0.25 })) });
  expect(reading()).toBe("マーカー 4 個 (帯を押すと足す)");
  await release();
  expect(reading()).toBe("マーカー 4 個 (帯を押すと足す)");
});

test("a drag ends when the strip is no longer as wide as when it was taken", async () => {
  await openClip({ project: WARPED });
  down(strip(), 240);
  move(strip(), 280);
  const wide = strip();
  vi.spyOn(wide, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 960, 16));
  up(wide, 280);
  await settled();
  expect(commandsSent()).toEqual([]);
  expect(reading()).toBe("マーカー 2 / 3 · 音の 500 ms");
});

test("a hit that already has a marker gets no second one", async () => {
  await openClip({ project: WARPED });
  const release = hold();
  for (const x of [296, 304]) {
    down(strip(), x);
    up(strip(), x);
  }
  await release();
  expect(commandsSent()).toEqual([added(30_000)]);
  expect(reading()).toBe("マーカー 3 / 4 · 音の 625 ms");
  // 丸めると同じ頭になる、6 px の少し外。
  await press(306.004);
  expect(commandsSent()).toHaveLength(1);
  expect(reading()).toBe("マーカー 3 / 4 · 音の 625 ms");
});

test("a drag ends where the main button is let go, also while the other one is still down", async () => {
  await openClip({ project: WARPED });
  down(strip(), 240);
  move(strip(), 280, 0, { buttons: 3, button: 2 });
  move(strip(), 280, 0, { buttons: 2, button: 0 });
  move(strip(), 360, 0, { buttons: 2, button: -1 });
  fireEvent.pointerUp(strip(), { clientX: 360, button: 2, pointerId: 5 });
  await settled();
  expect(commandsSent()).toEqual([moved(28_000)]);
});
