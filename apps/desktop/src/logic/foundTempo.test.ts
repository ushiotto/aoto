import { expect, test } from "vitest";
import type { SoundTempo, TempoEstimate } from "../types";
import { foundTempoText } from "./foundTempo";

const KNOWN: TempoEstimate = { state: "known", bpm: 87, half: 43.5, double: 174, first_frame: 24_000, steady: true };
const face = (change: Partial<SoundTempo>) =>
  foundTempoText({
    state: "told",
    tempo: {
      path: "/s/a.wav",
      seen: "s",
      shape: { channels: 1, sample_rate: 48_000, frames: 1 },
      estimate: KNOWN,
      ...change,
    },
  });

test("the tempo in the name comes first, and the heard one only when it differs", () => {
  expect(face({}).text).toBe("聞こえた 87 BPM");
  expect(face({ named_bpm: 87, beside_name: "same" }).text).toBe("名前 87 BPM");
  expect(face({ named_bpm: 174, beside_name: "half" }).text).toBe("名前 174、聞こえた 87 BPM (半分)");
  expect(face({ named_bpm: 43.5, beside_name: "double" }).text).toBe("名前 43.5、聞こえた 87 BPM (倍)");
  expect(face({ named_bpm: 120, beside_name: "different" }).text).toBe("名前 120、聞こえた 87 BPM (違う)");
});

test("the whole text says the first beat, the half and the double", () => {
  expect(face({ named_bpm: 174 }).title).toBe(
    "ファイルの名前では 174 BPM。聞こえたテンポ 87 BPM。1 拍め 0.5 秒。半分は 43.5、倍は 174 BPM",
  );
  const { first_frame: _, ...soft } = KNOWN;
  expect(face({ estimate: { ...soft, steady: false } }).title).toBe(
    "聞こえたテンポ 87 BPM (ゆれる。平均)。1 拍めは分からない。半分は 43.5、倍は 174 BPM",
  );
});

test("a sound without a tempo says why, and a name still counts", () => {
  const estimate: TempoEstimate = { state: "unknown", why: { reason: "no_pulse" } };
  const why = "テンポは分からない: くり返しが見つからない";
  expect(face({ estimate })).toEqual({ text: "テンポ不明", title: why });
  expect(face({ estimate, named_bpm: 90 })).toEqual({
    text: "名前 90 BPM",
    title: `ファイルの名前では 90 BPM。${why}`,
  });
});

test("nothing is said of a sound that could not be read", () => {
  expect(foundTempoText({ state: "unasked" }).text).toBe("");
  expect(foundTempoText({ state: "asking" }).text).toBe("テンポ …");
  const why = { text: "読めない", full: "読めない: x", lost: false };
  expect(foundTempoText({ state: "failed", why })).toEqual({ text: "読めない", title: "読めない: x" });
});
