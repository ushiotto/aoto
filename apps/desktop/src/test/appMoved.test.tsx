// 線が動かしているつまみ: 鳴っている値を見せ、しまってある値に印を置く。
import { act, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { fillOf } from "../logic/paramValue";
import { answering, DOC, renderApp, serve } from "./appHarness";
import { chainApp } from "./chainHarness";
import { playhead, slotState, view } from "./fixtures";
import type { Playhead } from "../types";
import { lfoAlong } from "./lfoFixtures";
import { openStrip } from "./lfoScreens";
import { tellMoving } from "./movingScreens";

vi.mock(import("../api"));

const DRIVE = { type: "device_param", device: 1002, param: "drive_db" } as const;
const slots = [slotState(10, 50, "playing")];
/** 音源のあるトラックの欄を開く。 */
async function opened(more: Partial<Playhead> = {}) {
  serve(view({ project: lfoAlong([], {}), playhead: playhead({ rolling: true, slots, ...more }) }));
  answering(chainApp);
  await renderApp();
  await openStrip();
}
const targets = [{ track: 10, target: DRIVE }];
const knob = () => screen.getByRole("slider", { name: "Bass 2 Drive Drive" });
const box = () => knob().querySelector(".stored-mark");
const number = () => knob().querySelector(".dial-value")?.textContent;
const told = (list: number, value: number | null, whole = true) =>
  tellMoving({ document: DOC, list, ...(whole && { targets }), values: [value] });

test("a knob shows the value that is heard, and marks the stored one", async () => {
  await opened();
  const stored = number();
  expect(box()).toBeNull();
  await told(1, 5);
  expect([number(), box() === null]).toEqual(["5.0 dB", false]);
  expect(knob().querySelector<HTMLElement>(".dial-fill")?.style.width).toBe(fillOf("drive_db", 5));
  expect(knob().title).toContain(`□ は、しまってある値 (${stored})`);
  // 手が持った: しまってある値が、鳴っている値。
  await told(1, null, false);
  expect([number(), box()]).toEqual([stored, null]);
});

test("the heard value is said once when the focus comes, and not again while it moves", async () => {
  await opened();
  await told(1, 5);
  act(() => {
    knob().focus();
  });
  await told(1, 6, false);
  expect(number()).toBe("6.0 dB");
  expect(knob().getAttribute("aria-valuenow")).toBe("5");
  act(() => {
    knob().blur();
  });
  expect(knob().getAttribute("aria-valuenow")).toBe("6");
});

test("a value held by hand is the stored one, whatever a late report says", async () => {
  const overrides = [{ track: 10, target: DRIVE, launch: 1 }];
  await opened({ overrides });
  const stored = number();
  await told(1, 5);
  expect([number(), box()]).toEqual([stored, null]);
});
