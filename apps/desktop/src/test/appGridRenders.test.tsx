// クリップを起動したとき、マス目を描くのは、マス目に新しいことがあるときだけ (大きい曲では、1 回ごとに 2,304 個のスロットを比べる)。
import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { slotLook } from "../logic/slotLook";
import type { SlotPhase } from "../types";
import { answering, holdNextAnswer, renderApp, serve, tellAudio } from "./appHarness";
import { app } from "./appRole";
import { down, settled, up } from "./chainHarness";
import { audioStatus, clip, note, playhead, project, slotState, track, view } from "./fixtures";
import { holdRead } from "./openClipSteps";

vi.mock(import("../api"));
vi.mock(import("../logic/slotLook"), { spy: true });

const song = () =>
  project({
    tracks: [1, 2, 3].map((id) =>
      track({
        id,
        name: `T${id}`,
        clips: [clip({ id: 100 + id, name: "Riff", notes: [note({ id: 900 + id })] }), null],
      }),
    ),
  });
const riff = (id: number) => screen.getByRole("button", { name: `T${id} シーン1 Riff` });
/** `step` のあと、答えが出そろうまでに、マス目を描いた回数 (1 回ごとに、どのスロットの見た目も 1 度ずつ作る)。 */
async function gridDraws(step: () => unknown): Promise<number> {
  vi.mocked(slotLook).mockClear();
  await step();
  await settled();
  return vi.mocked(slotLook).mock.calls.length / 6;
}
const launched = (id: number, phase: SlotPhase) => playhead({ rolling: true, slots: [slotState(id, 100 + id, phase)] });
/** 頼んだクリップが、次の境界で始まると答える。 */
const queue = (id: number) => {
  answering({ playhead: launched(id, "queued") });
};
const right = () => fireEvent.keyDown(screen.getByRole("main"), { key: "ArrowRight" });
const cut = () => fireEvent.keyDown(screen.getByRole("main"), { key: "x", metaKey: true });
const click = (id: number) => fireEvent.click(riff(id), { detail: 1 });
/** 音声スレッドに当たって、鳴りはじめた。 */
const starts = (id: number) => () => {
  act(() => {
    const { document, sequence } = app.current;
    vi.mocked(api.onPlayheadMoved).mock.lastCall?.[0]({ document, sequence, playhead: launched(id, "playing") });
  });
};

beforeEach(async () => {
  serve(view({ project: song() }));
  await renderApp();
  queue(1);
  click(1);
  await settled();
});

test("launching the open clip again draws the grid for the answer and for the start, and for nothing else", async () => {
  expect(await gridDraws(() => down(riff(1), 10, 10)), "押した").toBe(0);
  expect(await gridDraws(() => up(riff(1), 10, 10)), "離した").toBe(0);
  answering({ playhead: launched(1, "stopping") });
  expect(await gridDraws(() => click(1)), "答え").toBe(1);
  expect(await gridDraws(starts(1)), "鳴りはじめた").toBe(1);
});

test("launching another clip draws the grid once more, for the choice", async () => {
  queue(2);
  expect(await gridDraws(() => down(riff(2), 10, 10)), "押した").toBe(0);
  expect(await gridDraws(() => up(riff(2), 10, 10)), "離した").toBe(0);
  const deliver = holdNextAnswer();
  const early = await gridDraws(() => click(2));
  // クリップの中身を読んだ答えが、起動の答えを追い越すと、そちらが起動のことも伝える。どちらでも、1 回。
  const late = await gridDraws(deliver);
  expect(early + late, "選んだ、答え").toBe(2);
  expect(await gridDraws(starts(2)), "鳴りはじめた").toBe(1);
});

test("a clip that is opened draws the grid for the choice, and not when its content comes", async () => {
  screen.getByRole("main").focus();
  const deliver = holdRead();
  expect(await gridDraws(right), "選んだ").toBe(1);
  expect(screen.queryByRole("button", { name: /拍目のノート/u })).toBeNull();
  expect(await gridDraws(deliver), "中身が届いた").toBe(0);
  expect(screen.getByRole("button", { name: /拍目のノート/u })).toBeDefined();
});

const toldAudio = () => {
  act(() => {
    tellAudio(audioStatus({ serial: 99 }));
  });
};

test("what is not in the grid does not draw it", async () => {
  expect(await gridDraws(toldAudio), "音声の知らせ").toBe(0);
  const help = screen.getByRole("button", { name: /ショートカット/u });
  expect(await gridDraws(() => fireEvent.click(help)), "一覧を開いた").toBe(0);
  expect(screen.getByRole("alertdialog")).toBeDefined();
});

test("a press draws nothing while a clip is held to be pasted either", async () => {
  screen.getByRole("main").focus();
  expect(await gridDraws(cut), "持った").toBe(1);
  expect(riff(1).classList.contains("lifted")).toBe(true);
  expect(await gridDraws(() => down(riff(2), 10, 10)), "押した").toBe(0);
  expect(await gridDraws(() => up(riff(2), 10, 10)), "離した").toBe(0);
});
