import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import type { PlayheadChange, SamplesChange } from "../types";
import { NO_NEWS, toldNews, withNews } from "./news";

const { document, playhead } = view();
const loads: SamplesChange = { document, since: "5", sequence: "6", samples: [], files: [] };
const moved = (sequence: string, beats: number): PlayheadChange => ({
  document,
  sequence,
  playhead: { ...playhead, beats },
});

test("a correction of the position fits before and after the number that loading a sound added", () => {
  // どちらも、編集 (5 番) の答えより先に届いていた。
  for (const change of [moved("5", 3), moved("6", 3)]) {
    const shown = withNews(view({ sequence: "5" }), { ...NO_NEWS, moved: change, loads });
    expect([shown.sequence, shown.playhead.beats]).toEqual(["6", 3]);
  }
  expect(withNews(view({ sequence: "5" }), { ...NO_NEWS, moved: moved("4", 3), loads }).playhead).toEqual(playhead);
});

test("news is kept until there is a view to put it on", () => {
  const first = toldNews({ ...NO_NEWS, view: null }, { kind: "samples", change: loads });
  const both = toldNews(first, { kind: "moved", change: moved("6", 2) });
  expect(both).toEqual({ ...NO_NEWS, loads, moved: moved("6", 2), view: null });
  expect(withNews(view({ sequence: "5" }), both).playhead.beats).toBe(2);
});
