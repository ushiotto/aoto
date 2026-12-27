import { expect, test, vi } from "vitest";
import { eqDevice } from "../test/deviceFixtures";
import { project, track, view } from "../test/fixtures";
import type { View } from "../types";
import { createLine } from "./line";
import { createPresetActs, type PresetAct } from "./presetActs";
import type { Attempt, Attempting } from "./presetAttempt";
import { loadRequest } from "./presets";
import { heirsIn, NO_TRAIL, type Trail } from "./presetTrail";

const song = (revision: number, ...ids: number[]) =>
  view({ project: project({ tracks: [track({ devices: ids.map((id) => eqDevice({ id })) })] }), revision });
const SECOND = { host: 10, device: 2 };
const NEXT = "00000000000000a1.1";
const load = (seen: View): PresetAct => ({
  seen,
  at: "x",
  aim: SECOND,
  loads: true,
  build: (now, heirs) => loadRequest("A", SECOND, now, heirs),
});

/** アプリ役: `states` を順に読ませ、送った依頼には `answers` を順に返す。 */
function app(states: View[], answers: View[]) {
  const line = createLine();
  const sendFile = vi.fn<Attempting["sendFile"]>(() => {
    const answer = answers.shift() ?? view();
    return Promise.resolve({ sent: true, request: { op: "show" }, outcome: { ok: true, view: answer }, dropped: 0 });
  });
  const tell = vi.fn<(at: string, result: { bad: boolean; texts: readonly string[] }, continued: boolean) => void>();
  const trails: { last: Trail } = { last: NO_TRAIL };
  const act = createPresetActs({
    read: () => Promise.resolve(states.shift() ?? null),
    sendFile,
    failed: () => {},
    after: () => () => {},
    line,
    tell,
    moved: (trail) => {
      trails.last = trail;
    },
  });
  return { act, line, sendFile, tell, trails };
}
const over = () => {};

test("a load goes on from what the user's own load before it made, and says that it was waited for", async () => {
  const [one, two, three] = [song(0, 1, 2, 3), song(1, 1, 7, 3), song(2, 1, 8, 3)];
  const done = { presets: { folder: "/x", done: { did: "loaded", name: "A", key_left_out: false } } } as const;
  const { act, line, sendFile, tell, trails } = app(
    [one, two],
    [
      { ...two, ...done },
      { ...three, ...done },
    ],
  );
  act(load(one), over);
  act(load(one), over);
  expect(await line.idle()).toMatchObject({ done: 2 });
  expect(sendFile.mock.calls.map(([, request]) => request)).toMatchObject([
    { replaces: { id: 2 } },
    { replaces: { id: 7 } },
  ]);
  expect(tell.mock.calls.map(([, , continued]) => continued)).toEqual([false, true]);
  expect(heirsIn(trails.last, one.document)).toEqual(
    new Map([
      [2, 7],
      [7, 8],
    ]),
  );
});

test("a change that was not the user's own stops the load that waits, but what was pressed after it goes", async () => {
  const [one, other] = [song(0, 1, 2, 3), song(2, 1, 2, 3, 4)];
  const { act, line, sendFile } = app([other, other], []);
  act(load(one), over);
  act(load(other), over);
  expect(await line.idle()).toMatchObject({ unsent: 1, done: 1 });
  expect(sendFile).toHaveBeenCalledOnce();
});

test("an answer that belongs to another document teaches nothing about where devices went", async () => {
  const one = song(0, 1, 2, 3);
  const { act, line, trails } = app([one], [{ ...song(0, 1, 9, 3), document: NEXT }]);
  act(load(one), over);
  await line.idle();
  expect(heirsIn(trails.last, NEXT).size).toBe(0);
  expect(heirsIn(trails.last, one.document).size).toBe(0);
});

test("one that breaks says so, ends, and does not hold up the next", async () => {
  const one = song(0, 1, 2, 3);
  const { act, line, tell } = app([one, one], []);
  const ended = vi.fn<(done: Attempt | null) => void>();
  act(
    {
      ...load(one),
      build: () => {
        throw new Error("broken");
      },
    },
    ended,
  );
  act(load(one), ended);
  expect(await line.idle()).toMatchObject({ refused: 1, done: 1 });
  expect(tell.mock.calls[0]?.[1]).toEqual({ bad: true, texts: ["Error: broken"] });
  expect(ended.mock.calls.map(([done]) => done?.fate)).toEqual([undefined, "done"]);
});
