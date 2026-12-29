import { expect, test } from "vitest";
import { placement } from "../test/songRoll";
import { offsetText, setOffset } from "./songOffset";

const OWN = placement(7, 0, 8);
const typed = (text: string) => setOffset({ id: 10 }, OWN, text);

test("beats of 0 or more are sent for the placement; anything else sends nothing", () => {
  const sent = { type: "arrange_offset", track: { id: 10 }, placement: { clip: 7 } };
  expect([typed("1.5"), typed(" 0 ")]).toEqual([
    { ...sent, beats: 1.5 },
    { ...sent, beats: 0 },
  ]);
  expect(["", " ", "x", "-1", "Infinity"].map((text) => typed(text))).toEqual([null, null, null, null, null]);
});

test("the field shows the offset without a long tail", () => {
  expect([0, 1.5, 1 / 3].map((offset) => offsetText({ offset }))).toEqual(["0", "1.5", "0.333"]);
});
