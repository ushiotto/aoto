// EQ のハンドルのドラッグ: 周波数とゲインを 1 つの依頼で、⌥ とホイールで Q、矢印でも動く。
import { createEvent, fireEvent, waitFor } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { GESTURE_WINDOW_MS } from "../logic/gesture";
import { requests } from "./appHarness";
import { down, handleOf, hold, move, panel, settled, spoken, turnsSent, up } from "./chainHarness";

vi.mock(import("../api"));

/** 描かれている曲線。 */
const curve = () => panel().getByRole("figure").querySelector("path")?.getAttribute("d");

test("an EQ handle sends frequency and gain as one request, and the curve follows at once", async () => {
  const { handle } = await handleOf("Bell 1");
  const flat = curve();
  const deliver = hold();
  down(handle, 140, 60);
  move(handle, 240, 36);
  expect(turnsSent()).toMatchObject([{ values: "eq_bell1_hz=5000 eq_bell1_db=12" }]);
  expect(requests().at(-1)?.op).toBe("batch");
  expect(curve()).not.toBe(flat);
  // 同じ値のつまみも、一緒に動く。
  expect(spoken("Bass 6 EQ Bell 1 gain")).toBe("12 dB");
  up(handle, 240, 36);
  await deliver();
});

test("a cut moves only in frequency; with alt a handle moves only Q", async () => {
  const { handle } = await handleOf("Low cut");
  down(handle, 60, 60);
  move(handle, 160, 20);
  up(handle, 160, 20);
  await settled();
  down(handle, 160, 60, { altKey: true });
  // 途中で ⌥ を離しても、掴んだときの動きのまま。
  move(handle, 260, 48);
  up(handle, 260, 48);
  await settled();
  expect(turnsSent().map((turn) => turn.values)).toEqual(["eq_low_cut_hz=800", "eq_low_cut_q=1.2"]);
});

test("the wheel on a handle steps Q and does not scroll the panel", async () => {
  const { handle } = await handleOf("Bell 2");
  expect(fireEvent.wheel(handle, { deltaY: -100 })).toBe(false);
  fireEvent.wheel(handle, { deltaY: -100 });
  await waitFor(() => {
    expect(turnsSent().map((turn) => turn.values)).toEqual(["eq_bell2_q=1.12", "eq_bell2_q=1.26"]);
  });
  expect(new Set(turnsSent().map((turn) => turn.gesture)).size).toBe(1);
});

test("a wheel movement too small for a step is forgotten when the gesture is over", async () => {
  const { handle } = await handleOf("Bell 2");
  const wheel = (at: number) => {
    const event = createEvent.wheel(handle, { deltaY: -20 });
    Object.defineProperty(event, "timeStamp", { value: at });
    fireEvent(handle, event);
  };
  wheel(1000);
  wheel(1001 + GESTURE_WINDOW_MS);
  await settled();
  expect(requests()).toEqual([]);
  wheel(1002 + GESTURE_WINDOW_MS);
  await settled();
  expect(turnsSent().map((turn) => turn.values)).toEqual(["eq_bell2_q=1.12"]);
});

test("arrows on a handle move its frequency and its gain", async () => {
  const { user, handle } = await handleOf("Bell 1");
  handle.focus();
  await user.keyboard("{ArrowRight}{ArrowDown}");
  await settled();
  expect(turnsSent().map((turn) => turn.values)).toEqual(["eq_bell1_hz=561", "eq_bell1_db=-1"]);
});
