// 線と LFO の両方が動かすつまみ: 帯は、いま鳴っている線の値のまわりに描く。画面は、線の値を求めない。
import { act, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { positionOf } from "../logic/paramValue";
import type { Playhead } from "../types";
import { answering, DOC, external, renderApp, serve } from "./appHarness";
import { chainApp, down, move, up } from "./chainHarness";
import { playhead, view } from "./fixtures";
import { lfo, lfoAlong } from "./lfoFixtures";
import { openStrip } from "./lfoScreens";
import { tellMoving } from "./movingScreens";

vi.mock(import("../api"));

const DRIVE = { type: "device_param", device: 1002, param: "drive_db" } as const;
/** 曲の時間の線が Drive を動かし、LFO が上下に 1/10 ずつ揺らす。 */
const song = () =>
  lfoAlong([lfo({ targets: [{ target: DRIVE, depth: 0.1 }] })], { lines: [{ at: 1, target: DRIVE, points: 400 }] });
const along = (more: Partial<Playhead> = {}) => playhead({ rolling: true, ...more });
async function opened() {
  serve(view({ project: song(), playhead: along() }));
  answering(chainApp);
  await renderApp();
  await openStrip();
}
const knob = () => screen.getByRole("slider", { name: "Bass 2 Drive Drive" });
const band = () =>
  Array.from(knob().querySelectorAll<HTMLElement>(".swing-band")).flatMap(({ style }) => [
    Number(style.left.replace("%", "")),
    Number(style.width.replace("%", "")),
  ]);
/** 値 `value` のまわりの帯の、左の端と幅。 */
const around = (value: number) => [Number(((positionOf("drive_db", value) - 0.1) * 100).toFixed(1)), 20];
const heard = (value: number, whole = true) =>
  tellMoving({ document: DOC, list: 1, ...(whole && { targets: [{ track: 10, target: DRIVE }] }), values: [value] });

test("the band goes with the value that is heard, and waits for the first one", async () => {
  await opened();
  expect(band()).toEqual([]);
  await heard(12);
  expect(band()).toEqual(around(12));
  await heard(20, false);
  expect(band()).toEqual(around(20));
});

test("the band goes with the hand, from the press on and while the hand has the value", async () => {
  await opened();
  await heard(12);
  down(knob(), 10);
  expect(band()).toEqual(around(12));
  move(knob(), 30);
  const held = band();
  expect(held).not.toEqual(around(12));
  await heard(30, false);
  expect(band()).toEqual(held);
  up(knob(), 30);
});

test("a value held by hand has the band around the hand's value, whatever a late report says", async () => {
  await opened();
  const overrides = [{ track: 10, target: DRIVE, launch: 1 }];
  act(() => {
    external({ playhead: along({ overrides }) }, { op: "show" });
  });
  // 手の値は 0 dB で、つまみの左の端: 帯の下半分は、切れる。
  expect([knob().getAttribute("aria-valuenow"), band()]).toEqual(["0", [0, 10]]);
  await heard(39);
  expect(band()).toEqual([0, 10]);
});

test("when the song stops, the band stays where it is: the line of the song still has the value", async () => {
  await opened();
  await heard(12);
  act(() => {
    external({ playhead: playhead() }, { op: "show" });
  });
  // 止まったことは、知らせより先に届く。
  expect(band()).toEqual(around(12));
  await tellMoving({ document: DOC, list: 2, targets: [{ track: 10, target: DRIVE }], values: [12] });
  expect(band()).toEqual(around(12));
});
