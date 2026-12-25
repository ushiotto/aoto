import { expect, test } from "vitest";
import { samplerDevice } from "../test/samplerFixture";
import type { Source } from "./sampler";
import {
  handleReading,
  handlesOf,
  handleText,
  isLooped,
  outlinePath,
  overText,
  peakOf,
  percent,
  regionNotes,
  regionsOf,
} from "./waveform";

/** 2 秒の音。 */
const SOUND = { frames: 2000, sample_rate: 1000 };
const sampler = (overrides: Partial<Source> = {}) => samplerDevice(40, overrides);
const looped = (overrides: Partial<Source> = {}) =>
  sampler({ smp_loop: "enabled", smp_loop_start: 0.25, smp_loop_end: 0.75, smp_loop_fade_ms: 100, ...overrides });
const regions = (overrides: Partial<Source>) => regionsOf(looped(overrides), SOUND);
const handle = (from: Source, kind: string) => {
  const found = handlesOf(from, SOUND).find((one) => one.kind === kind);
  if (found === undefined) throw new Error(`no ${kind}`);
  return found;
};

const kinds = (from: Source) => handlesOf(from, SOUND).map(({ kind }) => kind);
const reading = (from: Source, kind: string) => handleReading(handle(from, kind), from, SOUND, 75, 300);

test("the outline follows the maxima to the right and the minima back, on a full-scale picture", () => {
  expect(
    outlinePath([
      [-500, 1000],
      [0, 200],
    ]),
  ).toBe("M0 50V0H500V40H1000V50H500V75H0Z");
  expect(outlinePath([])).toBe("");
});

test("a sound over 0 dB is shrunk to fit and says so; a quiet one is not blown up", () => {
  expect(outlinePath([[-2000, 1000]])).toBe("M0 50V25H1000V100H0Z");
  expect(peakOf([[-2000, 1000]])).toBe(2);
  expect(overText([[-2000, 1000]])).toContain("+6.0 dB");
  expect(overText([[-1000, 1000]])).toBeNull();
  expect(outlinePath([[-10, 10]])).toBe("M0 50V49.5H1000V50.5H0Z");
});

test("the loop stays inside the played region, and an empty region or loop does not exist", () => {
  expect(regions({ smp_start: 0.5, smp_end: 0.6 }).loop).toEqual({ from: 0.5, to: 0.6 });
  expect(regions({ smp_start: 0.8 }).loop).toBeNull();
  expect(regions({ smp_start: 0.8 }).played).toEqual({ from: 0.8, to: 1 });
  expect(regions({ smp_start: 0.6, smp_end: 0.6 }).played).toBeNull();
  // 1 フレームに満たない区間は、空。
  expect(regions({ smp_start: 0.5, smp_end: 0.5001 }).played).toBeNull();
  expect(regions({ smp_loop_start: 0.75 }).loop).toBeNull();
  expect(regions({ smp_loop: "disabled" }).loop).toBeNull();
  expect(regions({ smp_mode: "one_shot" }).loop).toBeNull();
  expect(isLooped(looped({ smp_mode: "one_shot" }))).toBe(false);
});

test("the crossfade ends at the seam and is no longer than the loop or the sound before it", () => {
  expect(regions({}).fade).toEqual({ from: 0.7, to: 0.75 });
  expect(regions({}).fadeMs).toBe(100);
  // ループの頭より手前は 0.5 秒。
  expect(regions({ smp_loop_fade_ms: 900 }).fadeMs).toBe(500);
  expect(regions({ smp_loop_fade_ms: 900, smp_start: 0.2 }).fadeMs).toBe(100);
  expect(regions({ smp_loop_fade_ms: 900, smp_loop_end: 0.3 }).fadeMs).toBe(100);
  expect(regions({ smp_loop_start: 0 }).fade).toBeNull();
  expect(regions({ smp_loop_fade_ms: 0 }).fade).toBeNull();
  // 逆再生では、つなぎ目は左で、手前の音は右にある。
  expect(regions({ smp_reverse: "enabled" }).fade).toEqual({ from: 0.25, to: 0.3 });
  expect(regions({ smp_reverse: "enabled", smp_end: 0.76 }).fadeMs).toBe(20);
});

test("what will not sound as it is set is said", () => {
  expect(regionNotes(sampler(), SOUND)).toEqual([]);
  expect(regionNotes(looped(), SOUND)).toEqual([]);
  expect(regionNotes(sampler({ smp_start: 1 }), SOUND)[0]).toContain("鳴りません");
  expect(regionNotes(looped({ smp_loop_end: 0.25 }), SOUND)[0]).toContain("くり返しません");
  expect(regionNotes(looped({ smp_loop_fade_ms: 900 }), SOUND)[0]).toContain("500 ms");
  expect(regionNotes(looped({ smp_loop_fade_ms: 100.4 }), SOUND)).toEqual([]);
  expect(regionNotes(looped({ smp_loop_fade_ms: 900, smp_mode: "one_shot" }), SOUND)).toEqual([]);
});

test("there is a handle for everything that has an effect, at its place", () => {
  expect(kinds(sampler())).toEqual(["start", "end"]);
  expect(kinds(looped())).toEqual(["start", "end", "loop-start", "loop-end", "fade"]);
  expect(kinds(looped({ smp_loop_end: 0.1 }))).toEqual(["start", "end", "loop-start", "loop-end"]);
  expect(handle(looped(), "fade").at).toBe(0.7);
  expect(handle(looped({ smp_loop_fade_ms: 0 }), "fade").at).toBe(0.75);
  expect(handle(looped({ smp_reverse: "enabled" }), "fade").at).toBe(0.3);
  expect(handle(looped({ smp_reverse: "enabled", smp_loop_fade_ms: 0 }), "fade").at).toBe(0.25);
  // 区間の外へ出たループの端も、置いた場所に見せる (掴んで戻せる)。
  expect(handle(looped({ smp_start: 0.5 }), "loop-start").at).toBe(0.25);
});

test("a handle reads the pointer as a share of the sound, the crossfade as seconds into the loop", () => {
  expect(reading(looped(), "start")).toEqual([0.25]);
  expect(reading(looped(), "loop-end")).toEqual([0.25]);
  // 枠いっぱいで 2 秒、つまみ 1 本ぶんは 1 秒。
  expect(reading(looped(), "fade")).toEqual([-0.5]);
  expect(reading(looped({ smp_reverse: "enabled" }), "fade")).toEqual([0.5]);
});

test("a handle is read out with its time in the sound", () => {
  expect(handleText(handle(looped(), "loop-start"), SOUND)).toBe("0.25 (500 ms)");
  expect(handleText(handle(looped(), "end"), SOUND)).toBe("1 (2 s)");
  expect(handleText(handle(looped(), "fade"), SOUND)).toBe("100 ms");
  expect(percent(0.123_456_7)).toBe("12.3457%");
});
