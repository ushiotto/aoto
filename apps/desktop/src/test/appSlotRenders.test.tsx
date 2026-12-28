// 答えが届くたびに、変わっていないスロットを描き直さない (大きい曲では、スロットが 2,304 個ある)。
import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { mapSlot } from "../logic/mapTargets";
import { answering, external, renderApp, sent, serve, strictly } from "./appHarness";
import { settled } from "./chainHarness";
import { clip, project, track, view } from "./fixtures";
import { press } from "./screenSteps";

vi.mock(import("../api"));
// スロットは、描くたびに 1 度、割り当ての名前を求める。
vi.mock(import("../logic/mapTargets"), { spy: true });

const songOf = (name = "A") =>
  project({
    tracks: Array.from({ length: 8 }, (_, at) =>
      track({ id: at + 1, name: `T${at + 1}`, clips: [clip({ id: 100 + at, name: at === 0 ? name : "Riff" }), null] }),
    ),
  });
/** 描いたスロット (トラック/シーン)。 */
const drawn = () => vi.mocked(mapSlot).mock.calls.map(([at, scene]) => `${at}/${scene}`);

beforeEach(async () => {
  serve(view({ project: songOf() }));
  await renderApp();
  await settled();
  vi.mocked(mapSlot).mockClear();
});

test("an answer that changes no slot draws none, though everything in it is new", async () => {
  act(() => {
    external({ revision: 1, project: { ...structuredClone(songOf()), tempo: 140 } }, { op: "show" });
  });
  await settled();
  expect(document.body.innerHTML).toContain("140");
  expect(drawn()).toEqual([]);
});

test("a clip that changed is drawn, and nothing else", async () => {
  act(() => {
    external({ revision: 1, project: songOf("B") }, { op: "show" });
  });
  await settled();
  expect(new Set(drawn())).toEqual(new Set(["1/1"]));
});

test("choosing another slot draws the two that changed", async () => {
  screen.getByRole("main").focus();
  fireEvent.keyDown(screen.getByRole("main"), { key: "ArrowRight" });
  await settled();
  const first = new Set(drawn());
  vi.mocked(mapSlot).mockClear();
  fireEvent.keyDown(screen.getByRole("main"), { key: "ArrowRight" });
  await settled();
  expect(first.size).toBe(1);
  expect(new Set(drawn()).size).toBe(2);
});

test("a slot that was not drawn again still sends what the newest screen shows", async () => {
  answering(strictly());
  act(() => {
    external({ revision: 7 }, { op: "show" });
  });
  await settled();
  expect(drawn()).toEqual([]);
  await press("T3 シーン1 Riff");
  await settled();
  expect(sent()).toMatchObject({ type: "clip_launch", track: { id: 3 }, scene: { clip: 102 } });
  expect(screen.queryByText(/実行せずに読み直しました/u)).toBeNull();
});
