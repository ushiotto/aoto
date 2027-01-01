// 音より短いオーディオクリップの、答え合わせ。答え (src/test/rules/) は、アプリのもの
// (crates/aoto-harness/tests/window_rules.rs)。落ちたら、アプリの決まりが正しい: src/logic/ の側を直す。
import { expect, it } from "vitest";
import { clipDrawing, clipNotes, clipTime } from "../logic/clipWave";
import { placedTime } from "../logic/slotClipTime";
import { project } from "./fixtures";
import { AUDIO, CUT_CLIPS, PLACED_CUTS, SOURCE } from "./rules/cutClips";

it.each(CUT_CLIPS)("$length beats at $tempo BPM are too short as the app says: $cut", ({ cut, ...time }) => {
  expect(clipDrawing(AUDIO, SOURCE, time).cut !== null).toBe(cut);
  const notes = clipNotes(AUDIO, SOURCE, time);
  expect(notes.some((note) => note.includes("拍で切れます"))).toBe(cut);
});

const placedRow = ({ tempo, tempos, length, start, end, offset }: (typeof PLACED_CUTS)[number]) =>
  placedTime(project({ tempo, tempos: [...tempos] }), { start, end, offset }, length);

it.each(PLACED_CUTS)(
  "$length beats from $start to $end (from beat $offset) over $tempos are cut as the app says: $needed",
  (row) => {
    expect(clipDrawing(AUDIO, SOURCE, placedRow(row)).cut !== null).toBe(row.needed !== null);
  },
);

/** 切れる配置ごとの、アプリの答えとの差 (拍)。 */
const apart = PLACED_CUTS.flatMap((row) =>
  row.needed === null ? [] : [Math.abs((clipTime(AUDIO, SOURCE, placedRow(row)) ?? 0) - row.needed)],
);

it("what is cut needs as many beats as the app says", () => {
  expect(apart.length).toBeGreaterThan(50);
  expect(Math.max(...apart)).toBeLessThan(1e-6);
});
