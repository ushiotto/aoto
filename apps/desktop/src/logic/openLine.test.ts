import { expect, test, vi } from "vitest";
import { tick } from "../test/closeHarness";
import { project, track, view } from "../test/fixtures";
import { at, CUTOFF, PAN } from "../test/laneFixtures";
import { createOpenedLines, lineOf } from "../test/linesSent";
import type { Envelope, View } from "../types";
import type { LinePlace } from "./lineContent";
import { createOpenLine, type OpenLineDeps } from "./openLine";
import type { Outcome } from "./refusal";

const line = (target: Envelope["target"], ...values: number[]): Envelope => ({
  target,
  points: values.map((value, beat) => at(beat, value)),
});
/** トラック 10 に `lines`、リターン 20 にパンの線がある曲の、revision `revision` の状態。 */
const song = (revision: number, lines: Envelope[], document = "a.1"): View =>
  view({
    document,
    revision,
    sequence: String(revision),
    project: project({
      tracks: [
        { ...track({ clips: [] }), lines: lines.map((own) => lineOf(own)) },
        { ...track({ id: 20, clips: [] }), lines: [lineOf(line(PAN, 1))] },
      ],
    }),
  });
const HERE: LinePlace = { track: 10, target: PAN };
const RETURN: LinePlace = { track: 20, target: PAN };

/** 本物の持ち主と、`app` の状態を渡すアプリ役。 */
function world(first: View) {
  const role = createOpenedLines();
  let app = first;
  const refused: Outcome = { ok: false, refusal: { kind: "rejected", message: "no" } };
  let isRefusing = false;
  const read = vi.fn<OpenLineDeps["read"]>((request) => {
    const place = request.track;
    const id = typeof place === "object" && "id" in place ? place.id : 0;
    const { target } = request;
    const own = target.type === "track_mix" ? target : CUTOFF;
    return Promise.resolve(isRefusing ? refused : role.read(app, { track: id, target: own }));
  });
  const opened = vi.fn<OpenLineDeps["opened"]>();
  const unread = vi.fn<OpenLineDeps["unread"]>();
  const due: (() => void)[] = [];
  const after: OpenLineDeps["after"] = (_, run) => {
    due.push(run);
    return () => {
      due.splice(due.indexOf(run), 1);
    };
  };
  const owner = createOpenLine({ read, after, opened, unread });
  return {
    read,
    opened,
    unread,
    owner,
    due,
    refuse: (refusing: boolean) => {
      isRefusing = refusing;
    },
    /** アプリが `next` になり、その知らせが画面に届く。 */
    tell: (next: View) => {
      app = next;
      return owner.seen(role.show(next));
    },
  };
}
const pointsOf = (shown: View | null) => {
  const own = shown?.project.open_line;
  return own && [own.track, own.line.points.length];
};

test("a line is read once when it is opened, by ids, and goes on being whole while the app tells of its changes", async () => {
  const { read, owner, tell, opened, due } = world(song(1, [line(PAN, 0, 1), line(CUTOFF, 200)]));
  owner.want(tell(song(1, [line(PAN, 0, 1), line(CUTOFF, 200)])), HERE);
  await tick();
  expect(read.mock.calls).toEqual([
    [{ op: "line_detail", track: { id: 10 }, target: { type: "track_mix", param: "pan" } }],
  ]);
  expect(opened.mock.calls.map(([own]) => pointsOf(own))).toEqual([[10, 2]]);
  // 変わっていない線は、付いてこなくても入る。変わった線は、付いてくる。
  for (const [next, count] of [
    [song(2, [line(PAN, 0, 1), line(CUTOFF, 300)]), 2],
    [song(3, [line(PAN, 0, 1, 0), line(CUTOFF, 300)]), 3],
    [song(4, [line(PAN, 0, 0.5, 0), line(CUTOFF, 300)]), 3],
  ] as const) {
    const shown = tell(next);
    owner.want(shown, HERE);
    expect(pointsOf(shown)).toEqual([10, count]);
  }
  expect(read).toHaveBeenCalledTimes(1);
  expect(due).toEqual([]);
});

test("a value without a line is not read, and its first line is", async () => {
  const { read, owner, tell, opened, unread } = world(song(1, []));
  owner.want(tell(song(1, [])), HERE);
  await tick();
  expect([read.mock.calls.length, unread.mock.calls.length]).toEqual([0, 0]);
  owner.want(tell(song(2, [line(PAN, 0.5)])), HERE);
  await tick();
  expect(read).toHaveBeenCalledTimes(1);
  expect(opened.mock.calls.map(([own]) => pointsOf(own))).toEqual([[10, 1]]);
});

test("a line that goes takes its points along, and comes back with them", async () => {
  const { read, owner, tell } = world(song(1, [line(PAN, 0, 1)]));
  owner.want(tell(song(1, [line(PAN, 0, 1)])), HERE);
  await tick();
  const without = tell(song(2, []));
  owner.want(without, HERE);
  expect(pointsOf(without)).toBeUndefined();
  const back = tell(song(3, [line(PAN, 0, 1)]));
  owner.want(back, HERE);
  await tick();
  expect(pointsOf(back)).toEqual([10, 2]);
  expect(read).toHaveBeenCalledTimes(1);
});

test("the same value of another track, and the line of another document, are other lines", async () => {
  const { read, owner, tell } = world(song(1, [line(PAN, 0, 1)]));
  const first = tell(song(1, [line(PAN, 0, 1)]));
  owner.want(first, HERE);
  await tick();
  owner.want(first, RETURN);
  expect(pointsOf(owner.seen(first))).toBeUndefined();
  await tick();
  expect(pointsOf(owner.seen(first))).toEqual([20, 1]);
  const other = tell(song(1, [line(PAN, 0, 1)], "a.2"));
  expect(pointsOf(other)).toBeUndefined();
  owner.want(other, RETURN);
  await tick();
  expect(read).toHaveBeenCalledTimes(3);
});

test("while the app refuses, the reason is told once and the line is read again after a pause", async () => {
  const { owner, tell, opened, unread, refuse, due } = world(song(1, [line(PAN, 0)]));
  refuse(true);
  owner.want(tell(song(1, [line(PAN, 0)])), HERE);
  await tick();
  expect(unread.mock.calls).toEqual([[expect.stringContaining("no")]]);
  refuse(false);
  due.shift()?.();
  await tick();
  expect(opened).toHaveBeenCalledTimes(1);
  owner.want(null, null);
  expect(unread).toHaveBeenLastCalledWith(null);
  expect(due).toEqual([]);
});

test("a request gets the points of the very state it is made from, or nothing", async () => {
  const { read, owner, tell } = world(song(1, [line(PAN, 0, 1)]));
  const first = tell(song(1, [line(PAN, 0, 1)]));
  owner.want(first, HERE);
  await tick();
  read.mockClear();
  const full = await owner.forSending(first, HERE);
  expect(pointsOf(full)).toEqual([10, 2]);
  expect(read).not.toHaveBeenCalled();
  // 読んだあとは、開いているほうに戻す。
  const other = await owner.forSending(first, RETURN);
  expect(pointsOf(other)).toEqual([20, 1]);
  expect(read.mock.calls.map(([{ track: own }]) => own)).toEqual([{ id: 20 }, { id: 10 }]);
  await tick();
  tell(song(5, [line(PAN, 0, 0.5)]));
  await expect(
    owner.forSending({ ...first, revision: 4, project: song(4, [line(PAN, 1)]).project }, HERE),
  ).resolves.toBeNull();
});
