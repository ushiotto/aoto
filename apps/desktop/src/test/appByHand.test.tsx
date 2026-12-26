// 手で上書きした値の印と、エンベロープに戻すボタン。
import { screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { settled } from "./chainHarness";
import { sentAll } from "./clipHarness";
import { playhead, slotState } from "./fixtures";
import { CUTOFF, PAN } from "./laneFixtures";
import { lane, openLane, SONG } from "./laneHarness";

vi.mock(import("../api"));

const slots = [slotState(10, 50, "playing")];
const by = (target: typeof CUTOFF) => ({ track: 10, target, launch: 1 });
const now = (...targets: (typeof CUTOFF)[]) => ({
  playhead: playhead({ rolling: true, slots, overrides: targets.map((target) => by(target)) }),
});
const all = () => screen.queryByRole("button", { name: "上書きをエンベロープに戻す" });
const one = () => lane().queryByRole("button", { name: "線に戻す" });

test("a driven value has no button to go back", async () => {
  await openLane(SONG, CUTOFF, now());
  expect([all(), one()]).toEqual([null, null]);
});

test("one value goes back from its lane, all of them from the bar", async () => {
  await openLane(SONG, CUTOFF, now(CUTOFF, PAN));
  expect(all()?.title).toBe("手で上書きした 2 つの値を、エンベロープに戻す");
  one()?.click();
  await settled();
  all()?.click();
  await settled();
  expect(sentAll()).toEqual([
    {
      command: {
        type: "envelope_resume",
        scope: {
          type: "value",
          track: { id: 10 },
          target: { type: "device_param", device: { id: 1004 }, param: "cutoff_hz" },
        },
      },
      gesture: undefined,
    },
    { command: { type: "envelope_resume", scope: { type: "all" } }, gesture: undefined },
  ]);
  expect(screen.getByText(/aoto --live envelope-resume --expected/u)).toBeDefined();
});

test("the lane of another value has no button", async () => {
  await openLane(SONG, CUTOFF, now(PAN));
  expect(all()).not.toBeNull();
  expect(one()).toBeNull();
});
