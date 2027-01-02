// 線が動かしているつまみを、手で動かす: いま鳴っている値から始まり、やめたら線に返す。
import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { Playhead, Request, View } from "../types";
import { answering, DOC, renderApp, serve } from "./appHarness";
import { chainApp, down, hold, move, settled, up } from "./chainHarness";
import { sentAll } from "./clipHarness";
import { playhead, slotState, view } from "./fixtures";
import { lfoAlong } from "./lfoFixtures";
import { openStrip } from "./lfoScreens";
import { tellMoving } from "./movingScreens";

vi.mock(import("../api"));

const DRIVE = { type: "device_param", device: 1002, param: "drive_db" } as const;
const knob = () => screen.getByRole("slider", { name: "Bass 2 Drive Drive" });
const sent = () => sentAll().map(({ command }) => command);
const drives = () => sent().flatMap((command) => (command.type === "device_set_param" ? [command.value] : []));
const key = (name: string) => {
  fireEvent.keyDown(document.activeElement ?? document.body, { key: name });
};

async function opened(more: Partial<Playhead> = {}) {
  const now = playhead({ rolling: true, slots: [slotState(10, 50, "playing")], ...more });
  serve(view({ project: lfoAlong([], {}), playhead: now }));
  answering(chainApp);
  await renderApp();
  await openStrip();
  await tellMoving({ document: DOC, list: 1, targets: [{ track: 10, target: DRIVE }], values: [12] });
}
/** 線に返す依頼だけを断る。 */
const keepingTheHand = (request: Request, current: View) =>
  JSON.stringify(request).includes("envelope_resume")
    ? { kind: "rejected" as const, message: "no way back" }
    : chainApp(request, current);
beforeEach(() => {
  vi.clearAllMocks();
});

test("a drag starts from the value that is heard", async () => {
  await opened();
  down(knob(), 10);
  await settled();
  expect(drives()).toEqual([]);
  move(knob(), 12);
  await settled();
  expect(drives()[0]).toBeGreaterThan(12);
  expect(drives()[0]).toBeLessThan(13);
  up(knob(), 12);
});

test("an arrow key moves one step from the value that is heard", async () => {
  await opened();
  act(() => {
    knob().focus();
  });
  key("ArrowRight");
  await settled();
  expect(drives()).toEqual([13]);
});

test("Escape puts the stored value back and gives the knob to its line", async () => {
  await opened();
  down(knob(), 10);
  move(knob(), 40);
  await settled();
  key("Escape");
  await settled();
  expect(sent().slice(-2)).toEqual([
    expect.objectContaining({ type: "device_set_param", param: "drive_db", value: 0 }),
    {
      type: "envelope_resume",
      scope: {
        type: "value",
        track: { id: 10 },
        target: { type: "device_param", device: { id: 1002 }, param: "drive_db" },
      },
    },
  ]);
});

test("Escape without a move sends nothing", async () => {
  await opened();
  down(knob(), 10);
  key("Escape");
  await settled();
  expect(sent()).toEqual([]);
});

test("Escape leaves a value that a hand held already with the hand", async () => {
  await opened({ overrides: [{ track: 10, target: DRIVE, launch: 1 }] });
  down(knob(), 10);
  move(knob(), 40);
  await settled();
  key("Escape");
  await settled();
  expect(sent().some(({ type }) => type === "envelope_resume")).toBe(false);
  expect(drives().at(-1)).toBe(0);
});

test("the field one types in begins with the value that is heard", async () => {
  await opened();
  fireEvent.doubleClick(knob());
  expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Bass 2 Drive Drive の新しい値" }).value).toBe("12");
});

test("the box is gone from the press on, though the line still reports", async () => {
  await opened();
  expect(knob().querySelector(".stored-mark")).not.toBeNull();
  down(knob(), 10);
  expect(knob().querySelector(".stored-mark")).toBeNull();
  up(knob(), 10);
});

test("the next key and the next drag go on from a value that waits for its answer", async () => {
  await opened();
  act(() => {
    knob().focus();
  });
  const release = hold();
  key("ArrowRight");
  key("ArrowRight");
  await release();
  expect(drives().at(-1)).toBe(14);

  const again = hold();
  key("ArrowRight");
  down(knob(), 10);
  move(knob(), 12);
  await again();
  expect(drives().at(-1)).toBeGreaterThan(13);
  up(knob(), 12);
});

test("when the knob cannot be given back, the stored value is there, and the reason is said", async () => {
  await opened();
  answering(keepingTheHand);
  down(knob(), 10);
  move(knob(), 40);
  await settled();
  key("Escape");
  await settled();
  expect(drives().at(-1)).toBe(0);
  expect(sent().filter(({ type }) => type === "envelope_resume")).toHaveLength(1);
  expect(document.querySelector(".status")?.textContent).toContain("実行できませんでした");
});
