// つまみの動きを、鳴っているクリップのエンベロープに書く: 書くボタン、値と一緒に送る動き、放したこと、書かなかった理由。
import { act, cleanup, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import * as api from "../api";
import type { Request, View } from "../types";
import { answering, external, requests } from "./appHarness";
import { chainApp, dial, down, hold, move, openChain, press, settled, spoken, up } from "./chainHarness";
import { tick } from "./closeHarness";
import { playhead } from "./fixtures";
import { leftovers } from "./leaks";
import { ARMED } from "./touchDesk";

vi.mock(import("../api"));

const DRIVE = "Bass 7 Saturator Drive";
const arm = () => screen.getByRole("button", { name: "つまみの動きを書く" });
const touches = () => requests().flatMap((request: Request) => (request.op === "touch" ? [request] : []));

const hear = (change: Partial<View>) => {
  act(() => {
    external(change, { op: "show" });
  });
};

/** 書くことになっている画面で、サチュレーターの Drive を掴む。 */
async function grabWriting(writing = ARMED) {
  await openChain();
  hear({ playhead: playhead({ rolling: true, writing }), revision: 2 });
  await settled();
  press("Bass 7 Saturator");
  const target = dial(DRIVE);
  down(target, 100);
  return target;
}

test("the switch asks for writing, and shows that it is on", async () => {
  await openChain();
  expect(arm().getAttribute("aria-pressed")).toBe("false");
  arm().click();
  await settled();
  expect(requests().at(-1)).toMatchObject({ op: "dispatch", command: { type: "envelope_arm", armed: true } });
  hear({ playhead: playhead({ writing: ARMED }), revision: 2 });
  await settled();
  expect(arm().getAttribute("aria-pressed")).toBe("true");
  arm().click();
  await settled();
  expect(requests().at(-1)).toMatchObject({ command: { type: "envelope_arm", armed: false } });
});

test("a drag tells every move it made, also those that were merged, and that it let go", async () => {
  const target = await grabWriting();
  const deliver = hold();
  for (const x of [110, 120, 130, 150]) move(target, x);
  up(target, 150);
  await deliver();
  await settled();
  const sent = touches();
  expect(sent.map((request) => request.grip.type)).toEqual(["held", "held", "released"]);
  expect(sent.map((request) => request.moves.map((one) => one.value))).toEqual([[2.4], [4.8, 7.2, 12], []]);
  expect(new Set(sent.map((request) => request.gesture)).size).toBe(1);
  expect(spoken(DRIVE)).toBe("12 dB");
});

/** 放したことにだけ、確かな答えをしないアプリ役。 */
const refusingReleases = (request: Request, current: View) =>
  request.op === "touch" && request.grip.type === "released"
    ? { kind: "outcome_unknown" as const, message: "?" }
    : chainApp(request, current);
/** 読み直しの答えが、断りが片づいたあとで届くようにする。 */
function lateReads() {
  const answer = vi.mocked(api.execute).getMockImplementation() ?? api.execute;
  vi.mocked(api.execute).mockImplementation(async (request) => {
    const outcome = await answer(request);
    if (request.op === "show") await tick();
    return outcome;
  });
}

test("a refused release waits before it is told again, and the wait ends with the window", async () => {
  const target = await grabWriting();
  answering(refusingReleases);
  lateReads();
  move(target, 110);
  up(target, 110);
  await act(() => tick(1000));
  expect(touches().map(({ grip }) => grip.type)).toEqual(["held", "released"]);
  expect(leftovers().join("\n")).toContain("useAfter.ts");
  cleanup();
  expect(leftovers().join("\n")).not.toContain("useAfter.ts");
});

test("why nothing was written is shown at the bottom", async () => {
  await grabWriting({ ...ARMED, refused: [{ reason: "stopped", track: null, target: null }] });
  expect(screen.getByText("線に書いていません: 曲が止まっています")).toBeDefined();
});
