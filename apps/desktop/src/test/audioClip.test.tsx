// オーディオトラックのスロットと、開いたオーディオクリップの上の帯。
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import { Slots } from "../components/Slots";
import type { Action } from "../logic/action";
import type { Slot } from "../logic/slots";
import { audioClip, BREAK, loops } from "./clipFixtures";
import { project, view } from "./fixtures";
import { StillRoll } from "./StillRoll";

const LOOPS = loops([audioClip({ id: 51 }), null]);
const SONG = project({ tracks: [LOOPS], assets: [BREAK] });

test("an open audio clip shows its file and keeps the launch settings and the length", async () => {
  const run = vi.fn<(action: Action) => void>();
  render(<StillRoll view={view({ project: SONG })} selected={{ track: 90, scene: 1 }} run={run} />);
  const user = userEvent.setup();
  expect(screen.getByText("Loops › Break")).toBeDefined();
  expect(screen.getByText("4 拍 · break.wav · 1 s · 48 kHz · ステレオ")).toBeDefined();
  expect(screen.queryByRole("button", { name: "全消去" })).toBeNull();
  const target = { track: { id: 90 }, scene: { clip: 51 } };
  await user.selectOptions(screen.getByRole("combobox", { name: "鳴っているときの起動" }), "止める");
  expect(run).toHaveBeenLastCalledWith({ type: "clip_set_launch_mode", ...target, mode: "toggle" });
  await user.click(screen.getByRole("button", { name: "クリップ削除" }));
  expect(run).toHaveBeenLastCalledWith({ type: "clip_clear", ...target });
});

test("a slot of an audio track launches its clip; an empty one opens on a double click and makes no note clip", async () => {
  const run = vi.fn<(action: Action) => void>();
  const select = vi.fn<(at: Slot) => void>();
  const rest = { feeds: [], active: [], moving: false, selected: null, run, select };
  render(<Slots view={view({ project: SONG })} track={LOOPS} scenes={SONG.scenes} {...rest} />);
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Loops シーン1 Break" }));
  expect(run).toHaveBeenLastCalledWith({ type: "clip_launch", track: { id: 90 }, scene: { clip: 51 } });
  const empty = screen.getByRole("button", { name: "Loops シーン2 空" });
  expect(empty.title).toContain("ダブルクリック");
  await user.dblClick(empty);
  expect(select).toHaveBeenLastCalledWith({ track: 90, scene: 2 });
  // ノートのクリップを作らないことは、src/logic/clips.test.ts (createClip)。
});
