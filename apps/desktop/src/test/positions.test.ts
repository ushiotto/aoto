// 曲の位置の読み書きの、答え合わせ。答え (src/test/rules/) は、アプリのもの
// (crates/aoto-harness/tests/window_rules.rs)。落ちたら、アプリの決まりが正しい: src/logic/ の側を直す。
import { expect, it } from "vitest";
import { formatPosition, parsePosition } from "../logic/transport";
import { POSITION_TEXTS, POSITIONS } from "./rules/positions";
import { steady } from "../logic/timed";

it.each(POSITION_TEXTS)("the text '$text' is read as the CLI reads it", ({ text, read }) => {
  expect(parsePosition(text)).toEqual(read);
});

it.each(POSITIONS)("beat $beats in $signature is written as the app writes it", ({ beats, signature, shown }) => {
  expect(formatPosition(beats, steady(signature)).split(":").map(Number)).toEqual(shown);
});
