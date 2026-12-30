import { expect, test } from "vitest";
import { audioStatus } from "../test/fixtures";
import type { Preview, PreviewState } from "../types";
import { SOUND_STOP, TWICE_MS } from "./preview";
import { askedPart, leavingPart, partSaid, refusedPart } from "./sliceHear";

const preview = (turn: number, state: PreviewState, path = "/tmp/song.assets/abc.wav"): Preview => ({
  settings: { level_db: -12, on_choosing: false },
  sound: { turn, path, peak_db: null, samples_over_0db: 0, gaps: 0, ...state },
});
const PART = { sha256: "abc", start: 10 };
const LOUD = preview(3, { state: "too_loud" });
const ASKED = askedPart(preview(2, { state: "ended" }), PART, null, 1000);
const left = (now: Preview) => leavingPart(audioStatus({ preview: now }), ASKED);

test("only a later press on the part that was too loud plays it as it is", () => {
  expect(ASKED).toMatchObject({ over: false, after: 2, why: null });
  const again = (at: number, start = 10, now = LOUD) => askedPart(now, { ...PART, start }, ASKED, at).over;
  expect([
    again(1000 + TWICE_MS),
    again(1100),
    again(9000, 11),
    again(9000, 10, preview(3, { state: "ended" })),
  ]).toEqual([true, false, false, false]);
  const over = { ...ASKED, over: true };
  expect(askedPart(preview(4, { state: "ended" }), PART, over, 1001).over, "続けて聞く").toBe(true);
});

test("leaving stops only the sound that was asked for here", () => {
  expect(left(preview(3, { state: "playing" }))).toEqual(SOUND_STOP);
  expect([
    left(preview(3, { state: "ended" })),
    left(preview(2, { state: "playing" })),
    left(preview(4, { state: "playing" }, "/Volumes/Kick.wav")),
  ]).toEqual([null, null, null]);
});

test("a part that was refused, failed or too loud says so", () => {
  expect(partSaid(LOUD, ASKED)).toContain("もう 1 度押すと");
  expect(partSaid(LOUD, { ...ASKED, why: "断られた" })).toBe("断られた");
  const refusal = { kind: "sound_gone", message: "abc.wav" } as const;
  expect(partSaid(preview(3, { state: "failed", refusal }), ASKED)).toContain("abc.wav");
  expect([partSaid(preview(3, { state: "playing" }), ASKED), partSaid(null, ASKED), partSaid(LOUD, null)]).toEqual([
    null,
    null,
    null,
  ]);
  expect(refusedPart({ sent: false })).toContain("送っていません");
});
