import { expect, test } from "vitest";
import { clip, project, track, view } from "../test/fixtures";
import { placement } from "../test/songRoll";
import { slots } from "../test/summary";
import { BOUNCE_LIMITS } from "../parameters";
import type { BounceReport, Track, View } from "../types";
import { bouncedIn, bounceNews, isLatest, placeOf, type Bounced, type BounceEnd } from "./bounceReport";

const REPORT: BounceReport = {
  asset: 40,
  track: 11,
  sample_rate: 48000,
  frames: 96000,
  peak_db: -3.25,
  samples_over_0db: 0,
  follows_tempo: true,
  follow_left: false,
};
const PLACED: Track = {
  ...track({ id: 11, name: "Bass (bounced)" }),
  song: { at: 1, list: [placement(61, 0, 8)] },
};
const SLOTS: Track = { ...PLACED, clips: slots([null, clip({ id: 62 })]) };
const viewOf = (own: Track, change: Partial<Parameters<typeof view>[0]> = {}) =>
  view({
    revision: 7,
    project: project({
      scenes: [
        { id: 1, name: "" },
        { id: 2, name: "" },
      ],
      tracks: [own],
    }),
    ...change,
  });
/** `now` を答えにして、できた知らせ。 */
const ended = (now: View, report: BounceReport = REPORT): Bounced => {
  const end = bouncedIn({ ...now, bounced: report });
  if (end === null) throw new Error("バウンスの答えではありません");
  return end;
};
const MAPPING = {
  source: { input: null, channel: 1, control: { cc: 7 } },
  target: { type: "track_mix", track: 10, param: "volume_db" },
  track: "Bass",
  name: null,
} as const;

test("the news names the new track, its length and peak, and what to look out for", () => {
  const end = ended(viewOf(PLACED));
  expect(bounceNews(end, true)).toEqual({
    text: "Bass (bounced) を作りました · 0:02.0 · ピーク -3.3 dB",
    notes: ["Undo 1 回で戻る (音声ファイルは残る)"],
    warnings: [],
  });
  const loud = { ...REPORT, peak_db: null, samples_over_0db: 3, cut_off_db: -40, follow_left: true };
  const news = bounceNews({ ...end, report: loud }, false);
  expect(news.text).toContain("無音");
  expect(news.notes).toEqual([]);
  expect(news.warnings.map((one) => one.slice(0, 10))).toEqual(
    ["0 dB を超えた値", `余韻が ${BOUNCE_LIMITS.tail_seconds} 秒より`, "もとのクリップのフォ"].map((one) =>
      one.slice(0, 10),
    ),
  );
  // 画面では鳴らない音が入っていることは、あとで何を編集しても言う。
  const long = { ...REPORT, streamed: ["a.wav", "b.wav"] };
  expect(bounceNews({ ...end, report: long }, false).notes).toEqual([
    "上限に入らない長い音 2 個も、少しずつ読んで入れました: a.wav、b.wav",
  ]);
  expect(bouncedIn(viewOf(PLACED))).toBeNull();
  const failed: BounceEnd = { from: "Bass", why: "silent", document: "x" };
  expect(bounceNews(failed, false)).toEqual({
    text: "Bass をバウンスできませんでした",
    notes: [],
    warnings: ["silent"],
  });
});

test("how the track it came from was silenced is told while the bounce is the newest edit", () => {
  const off = ended(viewOf(PLACED), { ...REPORT, kept: "off" });
  const muted = ended(viewOf(PLACED), { ...REPORT, kept: "muted" });
  expect(bounceNews(off, true).notes[0]).toBe("もとのトラックはオフにした");
  expect(bounceNews(muted, true).notes[0]).toContain("鍵なので、オフではなくミュートにした");
  expect(bounceNews(ended(viewOf(PLACED)), true).notes).toHaveLength(1);
  expect(bounceNews(off, false).notes).toEqual([]);
});

const firstNote = (own: View, report: BounceReport) => bounceNews(ended(own, report), true).notes[0];
test("in a song whose tempo changes, the news says at which tempo the sound was made, or that it will not follow", () => {
  const changing = viewOf(PLACED);
  const now = { ...changing, project: { ...changing.project, tempos: [{ at: 4, bpm: 90 }] } };
  const clipAt = { ...REPORT, scene: 1, tempo: 137.504 };
  expect(firstNote(now, clipAt)).toBe("曲の頭のテンポ (137.5 BPM) の音");
  const fixed = { ...REPORT, follows_tempo: false };
  expect(firstNote(now, fixed)).toBe("途中でテンポが変わるので、あとでテンポを変えても、この音はついていかない");
  // 変化についていく音と、変化が鳴らしたところより後ろの曲と、変わらない曲では、言うことがない。
  const undo = "Undo 1 回で戻る (音声ファイルは残る)";
  expect(firstNote(now, REPORT)).toBe(undo);
  expect([firstNote(now, { ...REPORT, tempo: 137.5 }), firstNote(changing, clipAt)]).toEqual([undo, undo]);
});

test("what the removed track took with it is told with the news, while the bounce is the newest edit", () => {
  const now = { ...viewOf(PLACED), bounced: REPORT, dropped_mappings: [MAPPING] };
  const end = ended(now);
  expect(bounceNews(end, true).notes[0]).toContain("MIDI の割り当て 1 個が消えた");
  expect(isLatest(end, now)).toBe(true);
  expect(isLatest(end, viewOf(PLACED, { revision: 8 }))).toBe(false);
  expect([isLatest(null, now), isLatest({ from: "Bass", why: "", document: now.document }, now)]).toEqual([
    false,
    false,
  ]);
});

test("the place of what was made is its slot or its first placement, until it is gone", () => {
  const end = ended(viewOf(PLACED));
  const clipEnd = ended(viewOf(SLOTS), { ...REPORT, scene: 2 });
  expect(placeOf(end, viewOf(PLACED))).toEqual({ track: 11, clip: 61 });
  expect(placeOf(clipEnd, viewOf(SLOTS))).toEqual({ track: 11, scene: 2 });
  expect(placeOf(clipEnd, viewOf(PLACED))).toBeNull();
  expect(placeOf(end, viewOf(track({ id: 10 })))).toBeNull();
  expect(placeOf({ from: "", why: "", document: end.document }, viewOf(PLACED))).toBeNull();
  expect(placeOf({ ...end, document: "other" }, viewOf(PLACED))).toBeNull();
});
