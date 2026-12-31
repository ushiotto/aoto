import { expect, expectTypeOf, test } from "vitest";
import { project, transport } from "../test/fixtures";
import type { Project, TimeSignature } from "../types";
import { meterOf, sameMeter, signatureAt, signatureAtStart, steady, tempoAt, tempoAtStart } from "./timed";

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
