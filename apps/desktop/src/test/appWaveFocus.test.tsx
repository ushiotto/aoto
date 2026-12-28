// 拡大した波形のフォーカス: 見えないハンドルに、キーを渡さない。
import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { UserEvent } from "@testing-library/user-event";
import { down, move, settled, up } from "./chainHarness";
import { changed, commandsSent, openClip, song, states } from "./clipHarness";
import { strip, WARPED } from "./warpHarness";
import { closer, flags, HALF, handle, pinch, sight, wheel, WHOLE } from "./waveHarness";

vi.mock(import("../api"));

const focus = (name: string) => {
  act(() => {
    handle(name).focus();
  });
};

test("the part follows the focus", async () => {
  await openClip();
  closer();
  focus("区間の終点");
  expect(sight()).toContain("500 ms〜1 s");
});

test("a handle that is moved elsewhere takes the part along only if it has the focus", async () => {
  await openClip();
  closer();
  changed(9, { project: song({ region: { start: 0, end: 40_000 } }), samples: states() });
  expect(sight()).toBe(HALF);
  focus("区間の終点");
  changed(10, { project: song({ region: { start: 0, end: 4000 } }), samples: states() });
  expect(handle("区間の終点").className).not.toContain("away");
  expect(document.activeElement).toBe(handle("区間の終点"));
});

/** 見えている始点を、外に出す。 */
const LEAVE = {
  "zooming in": async (user: UserEvent) => {
    await user.keyboard("=");
  },
  sliding: async (user: UserEvent) => {
    await user.keyboard("=");
    focus("区間の始点");
    wheel({ deltaX: 240 });
  },
};
test.each(["zooming in", "sliding"] as const)("a focused handle that leaves by %s hands the keys over", async (how) => {
  const user = await openClip();
  focus("区間の始点");
  await LEAVE[how](user);
  expect(sight()).toBe(HALF);
  expect(handle("区間の始点").className).toContain("away");
  expect(document.activeElement).toBe(screen.getByRole("figure", { name: "Loops Break の波形" }));
  await user.keyboard("{ArrowRight}");
  await settled();
  expect(commandsSent()).toEqual([]);
  // 拡大のキーは、そのまま効く。
  await user.keyboard("0");
  expect(sight()).toBe(WHOLE);
});

test("a pinch that also comes as a wheel zooms once, and the wheel works again after it", async () => {
  await openClip();
  pinch("gesturestart", 1);
  pinch("gesturechange", 2);
  expect(wheel({ deltaY: -60, ctrlKey: true })).toBe(false);
  expect(wheel({ deltaY: -60, ctrlKey: true })).toBe(false);
  expect(sight()).toBe(HALF);
  // 指は、波形の外で離れることもある。
  fireEvent(document.body, new Event("gestureend", { bubbles: true }));
  wheel({ deltaY: 500, ctrlKey: true });
  wheel({ deltaY: 500, ctrlKey: true });
  expect(sight()).toBe(WHOLE);
});

test("a pinch whose end never comes stops when the window is left", async () => {
  await openClip();
  pinch("gesturestart", 1);
  pinch("gesturechange", 2);
  expect(sight()).toBe(HALF);
  fireEvent.blur(window);
  wheel({ deltaY: 500, ctrlKey: true });
  wheel({ deltaY: 500, ctrlKey: true });
  expect(sight()).toBe(WHOLE);
  closer();
  // 戻ってから届いた続きは、そこを始めとして、飛ばない。
  fireEvent.blur(window);
  pinch("gesturechange", 4);
  expect(sight()).toBe(HALF);
});

test("a flag just outside the part is not grabbed", async () => {
  await openClip({ project: WARPED });
  closer();
  closer();
  // 見ているのは 24,050 から。旗 (24,000) は、左の端の 2 px 外。
  wheel({ deltaX: 242 });
  expect(flags()).toBe("");
  down(strip(), 1);
  move(strip(), 41);
  up(strip(), 41);
  await settled();
  expect(commandsSent().filter(({ type }) => type === "warp_marker_move")).toEqual([]);
});
