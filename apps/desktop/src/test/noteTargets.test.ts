// ノートごとの LFO が動かせる値の、答え合わせ。答え (src/test/rules/) は、本物の Command を実行したもの
// (crates/aoto-harness/tests/window_rules.rs)。落ちたら、アプリの決まりが正しい: src/logic/ の側を直す。
import { expect, it, test } from "vitest";
import { swaysWithNotes } from "../logic/lfoStart";
import { NOTE_TARGETS } from "./rules/noteTargets";

it.each(NOTE_TARGETS)("an LFO by note moves $param only if the app takes it", ({ param, refused }) => {
  expect(swaysWithNotes({ type: "device_param", device: 1, param })).toBe(refused === null);
});

test("nothing of the strip moves by note", () => {
  expect(swaysWithNotes({ type: "track_mix", param: "pan" })).toBe(false);
  expect(swaysWithNotes({ type: "send_level", to: 20 })).toBe(false);
});
