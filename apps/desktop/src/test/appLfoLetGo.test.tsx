// LFO のつまみの、離したあと: 答えが来るまで、離した値のまま描く。通らなかったら、もとの値に戻る。
import { screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { Request, View } from "../types";
import { answering, renderApp, serve } from "./appHarness";
import { chainApp, down, hold, move, up } from "./chainHarness";
import { commandsSent } from "./clipHarness";
import { view } from "./fixtures";
import { HOLD, lfo, lfoSong, PAN } from "./lfoFixtures";
import { openStrip } from "./lfoScreens";

vi.mock(import("../api"));

const dial = () => screen.getByRole("slider", { name: "LFO 1 が パン を動かす量" });
const value = () => dial().getAttribute("aria-valuenow");
/** 掴んで `by` px 動かして離す。返すのは、離す直前の値。200 px で端から端まで。 */
const turn = (by: number) => {
  down(dial(), 100);
  move(dial(), 100 + by);
  const held = value();
  up(dial(), 100 + by);
  return held;
};
/** 量の依頼を、中身に当てるアプリ役。 */
const app = (request: Request, current: View) => {
  const answer = chainApp(request, current);
  if ("kind" in answer || request.op !== "dispatch" || request.command.type !== "lfo_set_depth") return answer;
  return { ...answer, project: lfoSong([lfo({ targets: [{ target: PAN, depth: request.command.depth }] }), HOLD]) };
};
async function open() {
  serve(view({ project: lfoSong() }));
  answering(app);
  await renderApp();
  await openStrip();
}

test("the dial of an LFO stays where it was let go, and the next turn goes on from there", async () => {
  await open();
  expect(value()).toBe("-50");
  const release = hold();
  expect([turn(50), value()]).toEqual(["0", "0"]);
  expect(dial().className).toBe("dial");
  expect([turn(20), value()]).toEqual(["20", "20"]);
  await release();
  expect(commandsSent()).toMatchObject([
    { type: "lfo_set_depth", depth: 0 },
    { type: "lfo_set_depth", depth: 0.2 },
  ]);
});

test("a refused turn goes back, and takes the next with it", async () => {
  await open();
  answering({ kind: "rejected", message: "no" });
  const refuse = hold();
  turn(50);
  turn(20);
  await refuse();
  expect(commandsSent()).toHaveLength(1);
  expect(value()).toBe("-50");
});
