// ピアノロールの、クリップの起動の設定と、クリップの中の再生位置。
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import { PianoRoll } from "../components/PianoRoll";
import type { Action } from "../logic/action";
import type { SlotState } from "../types";
import { playhead, slotState, view } from "./fixtures";

const SELECTED = { track: 10, scene: 1 };
const TARGET = { track: { id: 10 }, scene: { clip: 50 } };

function renderAt(...slots: SlotState[]) {
  const run = vi.fn<(action: Action) => void>();
  const now = view({ playhead: playhead({ beats: 9, slots }) });
  const { container } = render(<PianoRoll view={now} selected={SELECTED} run={run} />);
  return { run, line: container.querySelector<HTMLElement>(".clip-playhead") };
}

test("the clip's own launch settings are edited where the clip is, addressed by id", async () => {
  const { run } = renderAt();
  const user = userEvent.setup();
  await user.selectOptions(screen.getByRole("combobox", { name: "このクリップの起動が待つ境界" }), "2 小節");
  expect(run).toHaveBeenLastCalledWith({ type: "clip_set_launch_quantize", ...TARGET, quantize: "two_bars" });
  await user.selectOptions(screen.getByRole("combobox", { name: "鳴っているときの起動" }), "止める");
  expect(run).toHaveBeenLastCalledWith({ type: "clip_set_launch_mode", ...TARGET, mode: "toggle" });
});

test("the playhead stands at the clip's own position", () => {
  // 6 拍めで起動した 4 拍のクリップは、9 拍めには 3 拍め。
  expect(renderAt({ ...slotState(10, 50), origin: 6 }).line?.style.left).toBe("75%");
});

test.each([
  ["waits", slotState(10, 50, "queued")],
  ["is silent while another one plays", slotState(11, 51)],
])("there is no playhead while the clip %s", (_name, slot) => {
  expect(renderAt(slot).line).toBeNull();
});
