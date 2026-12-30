// 録っている演奏の知らせを集める: 飛んだら頼み直し、古いものと別の演奏のものは出さない。描く数は、幅で決まる。
import { expect, test } from "vitest";
import { clip, project, track, view } from "../test/fixtures";
import type { PerformanceChange, PerformedSpan } from "../types";
import {
  clipsSoFar,
  grownFrom,
  grownWidth,
  hearPerformed,
  performedBlocks,
  performedName,
  performedNow,
  type Performed,
} from "./performed";

const DOC = view().document;
const SEEN = { seen: { start: 0, end: 32 }, width: 800 };
const span = (start: number, end: number, own: number | null = 1): PerformedSpan => ({ start, end, clip: own });
const change = (number: number, over: Partial<PerformanceChange> = {}): PerformanceChange => ({
  document: DOC,
  turn: 1,
  number,
  whole: false,
  tracks: [{ track: 10, spans: [span(0, number)] }],
  ...over,
});
const after = (...changes: PerformanceChange[]) => {
  let held: Performed | null = null;
  const missed = changes.map((one) => {
    const heard = hearPerformed(held, one);
    ({ held } = heard);
    return heard.missed;
  });
  const now = (own: number) => held?.tracks.get(own)?.spans.at(-1)?.end;
  return { missed, bass: now(10), lead: now(11), held };
};
const during = (own: { turn: number; began?: number }) => view({ song_recording: { clips: 0, knobs: 0, ...own } });
const WHOLE = change(1, { whole: true });

test("changes in order replace only the tracks they name", () => {
  const lead = change(2, { tracks: [{ track: 11, spans: [span(4, 7)] }] });
  expect(after(WHOLE, lead)).toMatchObject({ missed: [false, false], bass: 1, lead: 7 });
});

test("a missed change asks for the whole and draws nothing it cannot place, until the whole comes", () => {
  expect(after(WHOLE, change(3))).toMatchObject({ missed: [false, true], bass: 1 });
  const whole = change(4, { whole: true });
  expect(after(WHOLE, change(3), whole, change(5))).toMatchObject({ missed: [false, true, false, false], bass: 5 });
});

test("a window that opened in the middle asks, and a change that comes twice changes nothing", () => {
  expect(after(change(6))).toMatchObject({ missed: [true], held: null });
  expect(after(WHOLE, change(2), change(1))).toMatchObject({ missed: [false, false, false], bass: 2 });
});

test("what another performance or document played is not added to this one", () => {
  expect(after(WHOLE, change(2, { turn: 2 }))).toMatchObject({ missed: [false, true], held: null });
  expect(after(WHOLE, change(2, { document: "00000000000000a1.1" }))).toMatchObject({ held: null });
});

test("only the performance the view says is being recorded is shown", () => {
  const { held } = after(WHOLE);
  expect(performedNow(during({ turn: 1, began: 0 }), held)).toBe(held);
  for (const other of [
    view(),
    during({ turn: 1 }),
    during({ turn: 2, began: 0 }),
    { ...during({ turn: 1, began: 0 }), document: "00000000000000a1.1" },
  ])
    expect(performedNow(other, held)).toBeNull();
});

test("clips are counted with the ones that go on, stopped stretches are not", () => {
  const { held } = after(
    change(1, {
      whole: true,
      tracks: [
        { track: 10, spans: [span(0, 4), span(4, 8, null)], now: { start: 8, clip: 2 } },
        { track: 11, spans: [], now: { start: 0, clip: null } },
      ],
    }),
  );
  expect([clipsSoFar(held, true), clipsSoFar(held, false), clipsSoFar(null, true)]).toEqual([2, 1, 0]);
});

test("a clip is named after its slot, and one that is gone says so", () => {
  const song = project({ tracks: [track({ clips: [clip({ id: 7, name: "Riff" })] })] });
  expect([7, 8, null].map((id) => performedName(song, 10, id))).toEqual(["Riff", "消したクリップ", ""]);
});

test("wide spans are drawn one by one with a name, narrow ones together", () => {
  const spans = [
    span(0, 8),
    span(8, 16, null),
    ...Array.from({ length: 200 }, (_, at) => span(16 + at / 16, 16 + (at + 1) / 16)),
  ];
  const drawn = performedBlocks(spans, SEEN, (own) => `C${own}`);
  expect(drawn.slice(0, 2)).toEqual([
    { left: 0, width: 200, name: "C1", rest: false },
    { left: 200, width: 200, name: "Cnull", rest: true },
  ]);
  expect(drawn.length).toBeLessThan(6);
});

test("what goes on grows to the playhead, from the edge when it began before it, and is not drawn before its start", () => {
  const { seen, width } = SEEN;
  expect([4, 8, 40].map((beats) => grownWidth(seen, width, 4, beats))).toEqual(["", "100.0px", "700.0px"]);
  const later = { start: 8, end: 40 };
  expect([grownFrom(later, width, 4), grownWidth(later, width, 4, 12)]).toEqual([0, "100.0px"]);
});
