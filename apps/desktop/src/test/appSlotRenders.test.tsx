// 答えが届くたびに、変わっていないスロットを描き直さない (大きい曲では、スロットが 2,304 個ある)。運ぶドラッグは appSlotDragRenders.test.tsx。
import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { Clip, SlotState, View } from "../types";
import { answering, external, renderApp, sent, serve, strictly } from "./appHarness";
import { chainApp, dial, move, down, settled, turnsSent, up } from "./chainHarness";
import { clip, note, playhead, project, slotState, track, view } from "./fixtures";
import { recordingBecomes } from "./recordingHarness";
import { recording, takeResult } from "./recordingScene";
import { press } from "./screenSteps";
import { redrawn } from "./slotRenders";

vi.mock(import("../api"));
vi.mock(import("../logic/mapTargets"), { spy: true });

const riff = (pitch = 48) => clip({ id: 100, name: "A", notes: [note({ id: 900, pitch })] });
/** トラックが 8 本: はじめのシーンにはクリップがあり、2 つめは空。 */
const songOf = (first: Clip = riff()) =>
  project({
    tracks: Array.from({ length: 8 }, (_, at) =>
      track({ id: at + 1, name: `T${at + 1}`, clips: [at === 0 ? first : clip({ id: 100 + at, name: "Riff" }), null] }),
    ),
  });
const told = (change: Partial<View>) => () => {
  act(() => {
    external(change, { op: "show" });
  });
};

/** `slots` が動いている曲の、`revision` のときの表示。 */
const rolling = (revision: number, slots: SlotState[], beats = 0): Partial<View> => ({
  revision,
  project: songOf(),
  playhead: playhead({ beats, rolling: true, slots }),
});
const drawnNote = () => screen.getByRole("button", { name: /拍目のノート/u });

const right = () => fireEvent.keyDown(screen.getByRole("main"), { key: "ArrowRight" });

beforeEach(async () => {
  serve(view({ project: songOf() }));
  await renderApp();
  await settled();
});

test("an answer that changes no slot draws none, though everything in it is new", async () => {
  expect(await redrawn(told({ revision: 1, project: { ...songOf(), tempo: 140 } }))).toEqual([]);
  expect(document.body.innerHTML).toContain("140");
});

test("a clip that changed is drawn, and nothing else", async () => {
  const renamed = songOf(clip({ id: 100, name: "B" }));
  expect(await redrawn(told({ revision: 1, project: renamed }))).toEqual(["1/1"]);
});

test("choosing another slot draws the two that changed", async () => {
  screen.getByRole("main").focus();
  expect(await redrawn(right)).toEqual(["1/1"]);
  expect(await redrawn(right)).toEqual(["1/1", "2/1"]);
});

test("a knob draws no slot, neither at a step of a key nor along a drag", async () => {
  answering(chainApp);
  await press("T1 のデバイスチェーン");
  await settled();
  const knob = dial("T1 2 Drive Drive");
  expect(await redrawn(() => fireEvent.keyDown(knob, { key: "ArrowUp" }))).toEqual([]);
  down(knob, 0);
  expect(await redrawn(() => move(knob, 20))).toEqual([]);
  expect(await redrawn(() => move(knob, 40))).toEqual([]);
  expect(await redrawn(() => up(knob, 40))).toEqual([]);
  expect(turnsSent()).toHaveLength(3);
});

test("a launch draws the slots of its track, and the clip again when it starts, but not while it plays", async () => {
  answering(rolling(1, [slotState(3, 102, "queued")]));
  // 空のスロットは、押すと止まるものになった (説明が変わる)。
  expect(await redrawn(() => press("T3 シーン1 Riff"))).toEqual(["3/1", "3/2"]);
  expect(sent()).toMatchObject({ type: "clip_launch", track: { id: 3 } });
  expect(await redrawn(told(rolling(2, [slotState(3, 102)])))).toEqual(["3/1"]);
  expect(await redrawn(told(rolling(3, [{ ...slotState(3, 102), origin: 4, position: 2 }], 6)))).toEqual([]);
});

test("a note that moves in the open clip draws no slot", async () => {
  await press("T1 シーン1 A");
  await settled();
  answering({ project: songOf(riff(49)), revision: 1 });
  const before = drawnNote().getAttribute("aria-label");
  drawnNote().focus();
  expect(await redrawn(() => fireEvent.keyDown(drawnNote(), { key: "ArrowUp" }))).toEqual([]);
  expect(sent()).toMatchObject({ type: "note_move", pitch: 49 });
  expect(drawnNote().getAttribute("aria-label")).not.toBe(before);
});

test("a recording draws the slot it goes into when it starts and ends, and none while it goes on", async () => {
  const into = recording({ track: 5, scene: 2, frames: 0 });
  expect(await redrawn(() => recordingBecomes({ recording: into }))).toEqual(["5/2"]);
  expect(screen.getByRole("button", { name: "T5 シーン2 録音中" })).toBeDefined();
  const longer = () => recordingBecomes({ recording: { ...into, frames: 480_000 } });
  expect(await redrawn(longer)).toEqual([]);
  expect(await redrawn(() => recordingBecomes({ take: takeResult() }))).toEqual(["5/2"]);
});

test("a slot that was not drawn again still sends what the newest screen shows", async () => {
  answering(strictly());
  expect(await redrawn(told({ revision: 7 }))).toEqual([]);
  await press("T3 シーン1 Riff");
  await settled();
  expect(sent()).toMatchObject({ type: "clip_launch", track: { id: 3 }, scene: { clip: 102 } });
  expect(screen.queryByText(/実行せずに読み直しました/u)).toBeNull();
});
