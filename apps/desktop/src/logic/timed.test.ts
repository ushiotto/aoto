import { expect, expectTypeOf, test } from "vitest";
import { project, transport } from "../test/fixtures";
import type { Project, TimeSignature } from "../types";
import {
  barHolding,
  changing,
  meterOf,
  sameMeter,
  signatureAt,
  signatureAtStart,
  steady,
  tempoAt,
  tempoAtStart,
} from "./timed";

const waltz = project({ tempo: 97.5, transport: transport({ time_signature: { numerator: 3, denominator: 8 } }) });

test("the tempo and the signature of a song cannot be read without saying where", () => {
  expectTypeOf<Project["tempo"]>().not.toExtend<number>();
  expectTypeOf<Project["transport"]["time_signature"]>().not.toExtend<TimeSignature>();
});

test("they are what the app sent", () => {
  expect(tempoAtStart(waltz)).toBe(97.5);
  expect(tempoAt(waltz, 40)).toBe(97.5);
  expect(signatureAtStart(waltz)).toEqual({ numerator: 3, denominator: 8 });
  expect(signatureAt(meterOf(waltz), 40)).toEqual({ numerator: 3, denominator: 8 });
});

test("one signature always gives the same meter, so that nothing starts again when it is drawn again", () => {
  expect(meterOf({ ...waltz })).toBe(meterOf(waltz));
  expect(sameMeter(meterOf(waltz), steady({ numerator: 3, denominator: 8 }))).toBe(true);
  expect(sameMeter(meterOf(waltz), steady({ numerator: 3, denominator: 4 }))).toBe(false);
});

test("a change starts a bar, also in the middle of one, and two songs are the same only with the same changes", () => {
  const [four, three] = [
    { numerator: 4, denominator: 4 },
    { numerator: 3, denominator: 4 },
  ];
  const song = changing(four, [{ start: 6, signature: three }]);
  expect([0, 3, 4, 5.9, 6, 8.9, 9].map((beat) => barHolding(song, beat).bar)).toEqual([1, 1, 2, 2, 3, 3, 4]);
  expect(barHolding(song, 10)).toEqual({ bar: 4, start: 9 });
  expect([5.9, 6].map((beat) => signatureAt(song, beat))).toEqual([four, three]);
  expect(sameMeter(song, changing(four, [{ start: 6, signature: { ...three } }]))).toBe(true);
  expect(sameMeter(song, changing(four, [{ start: 7, signature: three }]))).toBe(false);
  expect(sameMeter(song, changing(four, [{ start: 6, signature: four }]))).toBe(false);
  expect(sameMeter(song, steady(four))).toBe(false);
});
