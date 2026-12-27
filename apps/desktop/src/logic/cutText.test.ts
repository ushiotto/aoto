import { expect, test } from "vitest";
import { cutMiddle } from "./cutText";

test("the end of a long name is kept apart, and nothing is lost", () => {
  expect(cutMiddle("Kick 909 long tail 124bpm.wav", 10)).toEqual(["Kick 909 long tail ", "124bpm.wav"]);
  expect(cutMiddle("Kick.wav", 10)).toEqual(["Kick.wav", ""]);
  expect(cutMiddle("0123456789", 10)).toEqual(["0123456789", ""]);
  expect(cutMiddle("", 3)).toEqual(["", ""]);
});

test("one visible letter is never split", () => {
  // 合成していない「が」と、2 つの符号でできた絵文字。
  expect(cutMiddle("ああ\u304B\u3099い", 2)).toEqual(["ああ", "\u304B\u3099い"]);
  expect(cutMiddle("ab👩‍🎤c", 2)).toEqual(["ab", "👩‍🎤c"]);
});
