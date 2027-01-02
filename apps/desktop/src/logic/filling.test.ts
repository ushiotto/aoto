import { expect, test, vi } from "vitest";
import { clip, note, project, track, view } from "../test/fixtures";
import { at, PAN } from "../test/laneFixtures";
import { windowed } from "../test/summary";
import type { View } from "../types";
import type { Courier } from "./courier";
import { fillFor, partsSeen } from "./filling";

/** クリップ 50 と、パンの線がある曲の、revision `revision` の状態。中身は、どちらも付いていない。 */
const bare = (changed = 0): View =>
  windowed(
    view({
      project: project({
        tracks: [
          {
            ...track({ clips: [clip({ id: 50, notes: [note({ id: 101 })] })] }),
            lines: [{ at: changed, target: PAN, points: 1 }],
          },
        ],
      }),
    }),
    null,
  );
const DETAIL = { track: 10, line: { target: PAN, points: [at(0, 0.5)] } };
const lined = (own: View): View => ({ ...own, project: { ...own.project, open_line: DETAIL } });
const desk = () => ({
  execute: vi.fn<Courier["execute"]>(),
  withClip: vi.fn<Courier["withClip"]>((base, id) => Promise.resolve(windowed(base, id))),
  withLine: vi.fn<Courier["withLine"]>((base) => Promise.resolve(lined(base))),
  withLists: vi.fn<Courier["withLists"]>((base) => Promise.resolve(base)),
  after: () => () => {},
  waiting: () => {},
});
const SEEN = lined(windowed(bare(), 50));

test("what was seen and has not changed is put in at once, the clip and the line alike", () => {
  const courier = desk();
  const entry = { chain: { base: bare() }, seen: partsSeen(SEEN) };
  expect(fillFor(courier, entry)).toBeNull();
  expect(entry.chain.base.project).toMatchObject({ open: { id: 50 }, open_line: DETAIL });
  expect(courier.withLine).not.toHaveBeenCalled();
});

test("a line that has changed since is read, and the clip stays", async () => {
  const courier = desk();
  const entry = { chain: { base: bare(7) }, seen: partsSeen(SEEN) };
  await fillFor(courier, entry);
  expect(courier.withLine.mock.calls.map(([, place]) => place)).toEqual([{ track: 10, target: PAN }]);
  expect(entry.chain.base.project).toMatchObject({ open: { id: 50 }, open_line: DETAIL });
  expect(fillFor(courier, entry)).toBeNull();
  expect(courier.withClip).not.toHaveBeenCalled();
});

test("a line that cannot be read is said to be unread, and nothing is asked for what was not seen", async () => {
  const courier = desk();
  courier.withLine.mockResolvedValue(null);
  const entry = { chain: { base: bare(7) }, seen: partsSeen(SEEN) };
  await fillFor(courier, entry);
  expect(entry).toHaveProperty("unread", true);
  expect(partsSeen(bare())).toEqual([]);
  expect(fillFor(courier, { chain: null, seen: partsSeen(SEEN) })).toBeNull();
});
