// オーディオトラックのスロットと、開いたオーディオクリップの欄。
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import { PianoRoll } from "../components/PianoRoll";
import { Slots } from "../components/Slots";
import type { Action } from "../logic/action";
import type { Slot } from "../logic/slots";
import type { SampleState, SampleStatus } from "../types";
import { audioClip, BREAK, loops } from "./clipFixtures";
import { project, view } from "./fixtures";

const LOOPS = loops([audioClip({ id: 51 }), null]);
const SONG = project({ tracks: [LOOPS], assets: [BREAK] });

function open(state: SampleStatus) {
  const run = vi.fn<(action: Action) => void>();
  const samples: SampleState[] = [{ asset: BREAK.id, state, bytes: 384_000, broken_samples: 0 }];
  render(<PianoRoll view={view({ project: SONG, samples })} selected={{ track: 90, scene: 1 }} run={run} />);
  return run;
}

test("an open audio clip shows its file and keeps the launch settings and the length", async () => {
  const run = open("ready");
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

test.each([
  ["missing", "ファイルが見つからない"],
  ["loading", "読み込んでいます"],
  ["over_budget", "上限を超える"],
] as const)("a clip whose sound is %s says so", (state, words) => {
  open(state);
  expect(screen.getByRole("status").textContent).toContain(words);
});

test("a slot of an audio track launches its clip and says how to fill an empty one", async () => {
  const run = vi.fn<(action: Action) => void>();
  const rest = { feeds: [], active: [], moving: false, selected: null, run, select: vi.fn<(at: Slot) => void>() };
  render(<Slots track={LOOPS} scenes={SONG.scenes} {...rest} />);
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Loops シーン1 Break" }));
  expect(run).toHaveBeenLastCalledWith({ type: "clip_launch", track: { id: 90 }, scene: { clip: 51 } });
  const empty = screen.getByRole("button", { name: "Loops シーン2 空" });
  expect(empty.title).toContain("clip-set-audio");
  // ノートのクリップを作らないことは、src/logic/clips.test.ts (createClip)。
});
