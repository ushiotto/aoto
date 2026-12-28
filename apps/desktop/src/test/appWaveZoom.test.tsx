// 波形の拡大: どこを見ているかは画面だけのもので、ドラッグのあいだは動かず、フォーカスと選択についていく。幅は 480 px。
import { act, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import * as api from "../api";
import { down, move, settled, up } from "./chainHarness";
import { changed, commandsSent, COPY, openClip, song, states, warped } from "./clipHarness";
import { audioClip } from "./clipFixtures";
import { closer, flags, HALF, handle, pinch, sight, wheel, WHOLE } from "./waveHarness";
import { press, reading, REFS, strip, WARPED } from "./warpHarness";

vi.mock(import("../api"));

const asked = () =>
  vi
    .mocked(api.execute)
    .mock.calls.flatMap(([request]) => (request.op === "sample_outline" && request.part ? [request.part] : []));
const beyondOf = (side: string) => document.querySelector<HTMLElement>(`.wave-beyond.${side}`);
const shape = () => document.querySelector(".wave-shape")?.getAttribute("d");
test("a pinch zooms around the pointer, asks for the part once, and sends no command", async () => {
  await openClip({ project: WARPED });
  expect(sight()).toBe(WHOLE);
  expect(wheel({ deltaY: -500, ctrlKey: true })).toBe(false);
  expect(wheel({ deltaY: -500, ctrlKey: true })).toBe(false);
  expect(sight()).toBe(HALF);
  expect(flags()).toBe("M500.00 0v10");
  await settled();
  expect(asked().at(-1)).toEqual({ start: 8192, end: 36_864, points: 4096 });
  const before = asked().length;
  wheel({ deltaX: 2 });
  await settled();
  expect(asked()).toHaveLength(before);
  expect(commandsSent()).toEqual([]);
});

test("a gesture of the trackpad zooms by how far the fingers went", async () => {
  await openClip();
  expect(pinch("gesturestart", 1)).toBe(true);
  pinch("gesturechange", 1.5);
  pinch("gesturechange", 2);
  pinch("gestureend", 2);
  expect(sight()).toBe(HALF);
  // 次のピンチは、また 1 から。
  pinch("gesturestart", 1);
  expect(sight()).toBe(HALF);
  pinch("gesturechange", 0.5);
  expect(sight()).toBe(WHOLE);
});

test("across moves the part without moving the panel, and the wheel up and down is left alone", async () => {
  await openClip();
  closer();
  expect(wheel({ deltaX: 96 })).toBe(false);
  expect(sight()).toContain("350 ms〜850 ms");
  expect(wheel({ deltaY: 96 })).toBe(true);
  expect(sight()).toContain("350 ms〜850 ms");
});

test("the buttons and the keys do the same, and 全体 comes back", async () => {
  const user = await openClip();
  await user.click(screen.getByRole("button", { name: "波形を拡大" }));
  expect(sight()).toBe(HALF);
  await user.click(screen.getByRole("button", { name: "波形を縮小" }));
  expect(sight()).toBe(WHOLE);
  await user.click(screen.getByRole("button", { name: "波形を拡大" }));
  await user.click(screen.getByRole("button", { name: "全体" }));
  expect(sight()).toBe(WHOLE);
  act(() => {
    handle("区間の始点").focus();
  });
  await user.keyboard("=");
  expect(sight()).toBe(HALF);
  await user.keyboard("-");
  expect(sight()).toBe(WHOLE);
  await user.keyboard("=0");
  expect(sight()).toBe(WHOLE);
  expect(commandsSent()).toEqual([]);
});

test("an edit keeps the part; another sound or another clip shows the whole again", async () => {
  await openClip({ project: WARPED });
  closer();
  changed(9, { project: song({ warp: warped(false) }), samples: states() });
  expect(sight()).toBe(HALF);
  changed(10, { project: song({}, audioClip({ id: 51, asset: COPY.id })), samples: states() });
  expect(sight()).toBe(HALF);
  changed(11, { project: song({}, audioClip({ id: 51, asset: 72 })), samples: states() });
  expect(sight()).toBe(WHOLE);
  changed(12, { project: song(), samples: states() });
  closer();
  expect(sight()).toBe(HALF);
  changed(13, { project: song({}, audioClip({ id: 52 })), samples: states() });
  expect(sight()).toBe(WHOLE);
});

test("the whole is drawn the same after a part that reached both ends", async () => {
  const user = await openClip();
  const before = shape();
  wheel({ deltaY: -500, ctrlKey: true });
  await settled();
  expect(shape()).not.toBe(before);
  await user.click(screen.getByRole("button", { name: "全体" }));
  expect(shape()).toBe(before);
});

test("what is outside is counted at the edge, not drawn there, and a press goes to it", async () => {
  const user = await openClip({ project: WARPED });
  expect([beyondOf("left"), beyondOf("right")]).toEqual([null, null]);
  closer();
  expect(handle("区間の終点").className).toContain("away");
  expect(beyondOf("right")?.textContent).toBe("3 ▶");
  expect(beyondOf("right")?.getAttribute("aria-label")).toBe("右の外に 3 つ: 区間の終点、フェードアウト、マーカー 3");
  await user.click(screen.getByRole("button", { name: /^右の外に/u }));
  expect(sight()).toContain("500 ms〜1 s");
  expect(handle("区間の終点").className).not.toContain("away");
});

test("the part follows the chosen marker, by keys and when it is moved out", async () => {
  const user = await openClip({ project: WARPED });
  closer();
  await press(240);
  act(() => {
    strip().focus();
  });
  await user.keyboard("{Meta>}{ArrowRight}{/Meta}");
  expect(reading()).toContain("マーカー 3 / 3");
  expect(sight()).toContain("500 ms〜1 s");
});

test("nothing moves the part while a marker or a handle is held, and a pixel is what is seen", async () => {
  await openClip({ project: WARPED });
  closer();
  down(strip(), 240);
  move(strip(), 280);
  expect(wheel({ deltaY: -500, ctrlKey: true })).toBe(false);
  wheel({ deltaX: 200 });
  expect(sight()).toBe(HALF);
  up(strip(), 280);
  await settled();
  // 40 px は、半分に見えている帯の 1/12。
  expect(commandsSent()).toEqual([{ type: "warp_marker_move", ...REFS, marker: 2, frame: 26_000, beat: 1 }]);
  const start = handle("フェードイン");
  down(start, 0);
  closer();
  expect(sight()).toBe(HALF);
  up(start, 0);
  closer();
  expect(sight()).not.toBe(HALF);
});

test("a sound with too many hits gets its marks where it is looked at closely", async () => {
  await openClip({ project: song({ warp: warped() }, audioClip({ id: 51, asset: 72 })) });
  expect(screen.getByText(/うしろの 904 個は、拡大すると/u)).not.toBeNull();
  closer(480);
  await settled();
  expect(document.querySelector(".marker-hits")?.getAttribute("d")).toBe("M250 6v4M750 6v4M875 6v4M916.5 6v4");
  expect(screen.queryByText(/うしろの 904 個/u)).toBeNull();
});

test("until the closer picture comes, the whole one is stretched", async () => {
  await openClip();
  closer();
  expect(shape()).toBe("M0 50V0H1000V75H0Z");
  await settled();
  // 答えは 8,192〜36,864 フレームの 2 点で、見ているのは 12,000〜36,000。
  expect(shape()).toBe("M0 50V0H438.67V25H1000V62.5H438.67V75H0Z");
});
