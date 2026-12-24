import { expect, test } from "vitest";
import { formatHz, stepBits, stepCutoff, stepRate, stepResonance } from "./sound";

test("crusher steps down from off and back up to off", () => {
  expect(stepBits(0, -1)).toBe(16);
  expect(stepBits(16, -1)).toBe(12);
  expect(stepBits(1, -1)).toBe(1);
  expect(stepBits(12, 1)).toBe(16);
  expect(stepBits(16, 1)).toBe(0);
  expect(stepBits(0, 1)).toBe(0);
  expect(stepRate(0, -1)).toBe(22050);
  expect(stepRate(22050, 1)).toBe(0);
});

test("values set from the CLI snap to the neighbouring step", () => {
  expect(stepBits(7, -1)).toBe(6);
  expect(stepBits(7, 1)).toBe(8);
  expect(stepRate(3000, -1)).toBe(2000);
  expect(stepRate(3000, 1)).toBe(4000);
  expect(stepRate(60, -1)).toBe(500);
  expect(stepRate(48000, 1)).toBe(0);
});

test("cutoff moves by a third of an octave inside its range", () => {
  expect(stepCutoff(1000, 1)).toBe(1260);
  expect(stepCutoff(1000, -1)).toBe(794);
  expect(stepCutoff(20, -1)).toBe(20);
  expect(stepCutoff(19000, 1)).toBe(20000);
});

test("resonance moves by 0.1 without float noise", () => {
  expect(stepResonance(0.7, 1)).toBe(0.8);
  expect(stepResonance(0.30000001192092896, -1)).toBe(0.2);
  expect(stepResonance(1, 1)).toBe(1);
  expect(stepResonance(0, -1)).toBe(0);
});

test("frequencies are shown compactly", () => {
  expect(formatHz(794)).toBe("794");
  expect(formatHz(1260)).toBe("1.3k");
  expect(formatHz(11025)).toBe("11k");
});
