import { expect, test } from "vitest";
import type { Preview, PreviewTempo, SoundTempo, TempoEstimate } from "../types";
import { foundTempoText, paceText } from "./foundTempo";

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

const HEARD = { speed: "followed", from: 87.04, by: "estimate", song: 128 } as const;
const AT: NonNullable<Preview["sound"]> = {
  turn: 1,
  path: "/s/a.wav",
  state: "playing",
  peak_db: null,
  samples_over_0db: 0,
  gaps: 0,
};
const preview = (tempo: PreviewTempo): Preview => ({
  settings: { level_db: -12, on_choosing: false, follow_tempo: true },
  sound: { ...AT, tempo },
});
const say = (now: Preview | null, path = "/s/a.wav") => paceText({ state: "unasked" }, now, path);

test("the speed of the sound that was played is said, and where its tempo is from", () => {
  expect(say(preview(HEARD))).toEqual({
    text: "87 → 128 BPM",
    title: "聞こえたテンポ 87 BPM の音を、曲の 128 BPM で鳴らした。高さは変わらない",
  });
  expect(say(preview({ ...HEARD, by: "name" })).title).toContain("名前のテンポ 87 BPM");
  const unknown = { speed: "own", why: { reason: "no_tempo", why: { reason: "soft" } } } as const;
  expect(say(preview(unknown))).toEqual({
    text: "もとの速さ (テンポ不明)",
    title: "もとの速さで鳴らした。テンポは分からない: 打音がなく、ゆっくりふくらむだけ",
  });
  expect(paceText({ state: "asking" }, preview(HEARD), "/s/a.wav").title).toContain("。波形のあとで");
});

test("no speed is said of another sound, of one still being read, or while it does not follow", () => {
  const { settings } = preview(HEARD);
  const off: Preview = { ...preview(HEARD), settings: { level_db: -12, on_choosing: false } };
  for (const now of [null, { settings, sound: AT }, off]) expect(say(now).text).toBe("");
  expect(say(preview(HEARD), "/s/b.wav").text).toBe("");
});
