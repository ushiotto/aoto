import { expect, test } from "vitest";
import { runtime, transport, view } from "../test/fixtures";
import { kept, recording, studio, summary, takeResult } from "../test/recordingScene";
import type { AudioRefusalReason, KeptReason, RecordState, TakeEnd } from "../types";
import { lengthText, liveText, resultText } from "./recordingText";

const still = view({ project: studio() });
const playing = view({ project: studio(), runtime: runtime({ transport: { ...runtime().transport, playing: true } }) });

test("lengths are written in seconds, then in minutes", () => {
  expect(lengthText(0, 48_000)).toBe("0.0 秒");
  expect(lengthText(48_000 * 59 + 47_999, 48_000)).toBe("59.9 秒");
  expect(lengthText(48_000 * 125, 48_000)).toBe("2 分 05 秒");
  expect(lengthText(10, 0)).toBe("10.0 秒");
});

test.each<[RecordState, string, string, boolean]>([
  ["opening", "入力を開いています", "許可してください", true],
  ["waiting", "録音待ち", "再生すると録りはじめます", true],
  ["recording", "録音中", "Voice › シーン 2", true],
  ["finishing", "録り終えました", "残りの音を書いています", false],
  ["publishing", "録り終えました", "クリップにしています", false],
])("%s says what it is and what it waits for", (state, title, detail, stoppable) => {
  const text = liveText(recording({ state }), still);
  expect(text).toMatchObject({ title, stoppable });
  expect(text.detail).toContain(detail);
  expect(text.detail).toContain("Voice › シーン 2");
});

test("what is waited for depends on the song and the punch range", () => {
  const waiting = recording({ state: "waiting" });
  expect(liveText(waiting, playing).detail).toContain("次の境界から");
  const punch = { enabled: true, start: 4, end: 8 };
  const punched = { ...playing, project: { ...playing.project, transport: transport({ punch }) } };
  expect(liveText(waiting, punched).detail).toContain("パンチの範囲を待っています");
});

test("a slot of another document or a slot that is gone is not named after what is there now", () => {
  expect(liveText(recording({ document: "00000000000000a1.7" }), still).detail).toContain("前の文書");
  expect(liveText(recording({ scene: 99 }), still).detail).toContain("もう無いスロット");
});

test("a take that went well says so and nothing else", () => {
  expect(resultText(takeResult())).toEqual({ title: "録音しました (2.0 秒)", notes: [], troubled: false });
  expect(resultText(takeResult({ summary: summary({ end: "punched_out" }) })).notes).toEqual([]);
});

const ENDS: Exclude<TakeEnd, "asked" | "punched_out">[] = [
  "transport_stopped",
  "moved",
  "document_replaced",
  "output_lost",
  "input_lost",
  "write_failed",
  "too_long",
  "crowded",
  "song_full",
  "clip_left",
  "clip_full",
  "quit",
];
test("every end that was not asked for has its own words", () => {
  const texts = ENDS.map((end) => resultText(takeResult({ summary: summary({ end }) })).notes);
  for (const notes of texts) expect(notes).toEqual([expect.stringContaining("そこで終わりました")]);
  expect(new Set(texts.flat()).size).toBe(ENDS.length);
});

test("a kept take says why and where to go on", () => {
  const { title, notes, troubled } = resultText(
    takeResult({
      fate: kept(),
      gaps: [{ at: 0, frames: 4_800, why: "device" }],
    }),
  );
  expect(title).toBe("クリップにできず、テイクとして残しました (2.0 秒)");
  expect(notes).toEqual([
    "理由: Voice › Verse には、もうほかのクリップがあります",
    "欠け 1 か所 (計 100 ms。無音で埋めました)",
    expect.stringContaining("「テイク…」"),
  ]);
  expect(troubled).toBe(true);
});

// 理由の言葉は、種類から作る。アプリの文は、ほかに言いようのない失敗のときだけ。
test("every reason for keeping a take has its own words, with the names of the track and the scene", () => {
  const reasons: KeptReason[] = [
    "slot_taken",
    "track_gone",
    "scene_gone",
    "other_document",
    "quitting",
    "cancelled",
    "failed",
  ];
  const words = reasons.map((reason) => resultText(takeResult({ fate: kept(reason) })).notes.join("\n"));
  expect(new Set(words).size).toBe(reasons.length);
  expect(words.filter((text) => /id:|clip-clear|already/u.test(text))).toEqual([]);
  expect(words.at(-1)).toContain("ディスクの空き");
  expect(words[1]).toContain("「Voice」");
  expect(words[2]).toContain("「Verse」");
});

test("a silent take that also could not be written says both", () => {
  const { notes } = resultText(takeResult({ trouble: "no space left", summary: summary({ silent: true }) }));
  expect(notes).toEqual([expect.stringContaining("すべて無音"), "no space left"]);
});

test("gaps, dropouts, a drifting clock, silence and missing times are all told", () => {
  const { notes } = resultText(
    takeResult({
      gaps: [
        { at: 0, frames: 480, why: "overrun" },
        { at: 900, frames: 480, why: "early" },
        { at: 9_000, frames: 48_000, why: "cut" },
      ],
      xruns: 3,
      silence: "the app's own words about silence",
      summary: summary({ silent: true, drifted: true, slip_frames: -96, timed: false }),
    }),
  );
  expect(notes).toEqual([
    "欠け 2 か所 (計 20 ms。無音で埋めました)",
    "終わりが、頼んだところより手前で切れています",
    expect.stringContaining("すべて無音"),
    "入力と出力の時計が 2 ms ずれました",
    "デバイスが時刻を言わないので、頭の位置は見積もりです",
    "入力の取りこぼしの知らせ 3 回",
  ]);
  // 書けなかった理由は、アプリの文のまま。
  expect(resultText(takeResult({ trouble: "no space left" })).notes).toEqual(["no space left"]);
});

test.each<[AudioRefusalReason, string]>([
  ["permission_denied", "プライバシーとセキュリティ"],
  ["no_device", "つないで"],
  ["unknown_device", "選び直して"],
  ["unsupported_input", "選び直して"],
  ["input_lost", "つなぎ直して"],
  ["open_failed", "ほかのアプリ"],
  ["input_busy", "少し待って"],
  ["not_playing", "もう 1 度"],
  ["devices_unavailable", "the app said this"],
])("an input refused with %s says what to do", (reason, words) => {
  const refusal = { reason, message: "the app said this" };
  const text = resultText(takeResult({ fate: { state: "nothing" }, frames: 0, summary: null, refusal }));
  expect(text.title).toBe("録音しませんでした");
  expect(text.notes).toEqual([expect.stringContaining(words)]);
  expect(text.troubled).toBe(true);
});
