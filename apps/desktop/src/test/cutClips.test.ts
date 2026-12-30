// 音より短いオーディオクリップの、答え合わせ。答え (src/test/rules/) は、アプリのもの
// (crates/aoto-harness/tests/window_rules.rs)。落ちたら、アプリの決まりが正しい: src/logic/ の側を直す。
import { expect, it } from "vitest";
import { clipDrawing, clipNotes } from "../logic/clipWave";
import { AUDIO, CUT_CLIPS, SOURCE } from "./rules/cutClips";

it.each(CUT_CLIPS)("$length beats at $tempo BPM are too short as the app says: $cut", ({ cut, ...time }) => {
  expect(clipDrawing(AUDIO, SOURCE, time).cut !== null).toBe(cut);
  const notes = clipNotes(AUDIO, SOURCE, time);
  expect(notes.some((note) => note.includes("拍で切れます"))).toBe(cut);
});
