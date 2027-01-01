import { expect, test } from "vitest";
import type { ExportReport, StemReport } from "../types";
import { asset } from "../test/samplerFixture";
import { exportNews, formatLength, namedIn } from "./exportReport";

const report = (change: Partial<ExportReport> = {}): ExportReport => ({
  frames: 48000,
  seconds: 64.46,
  peak_db: -3.21,
  rms_db: -20,
  samples_over_0db: 0,
  lufs: -10.94,
  loudness_range: 6.21,
  true_peak_db: -2.88,
  ...change,
});

test("the end of an export names the file, its length and its peak", () => {
  expect(exportNews({ out: "/music/song.wav", format: "f32", report: report() })).toEqual({
    text: "song.wav を書き出しました · 1:04.5 · ピーク -3.2 dB (True Peak -2.9 dBTP) · -10.9 LUFS (幅 6.2 LU)",
    notes: [],
    warnings: [],
  });
  expect(exportNews({ out: "/a.wav", format: "f32", report: report({ peak_db: null }) }).text).toContain("無音");
});

const told = (change: Partial<ExportReport>) =>
  exportNews({ out: "/a.wav", format: "f32", report: report(change) }).text;

const notesOf = (change: Partial<ExportReport>) =>
  exportNews({ out: "/a.wav", format: "i24", report: report(change) }).notes;

test("a loudness that the peak kept away, and a peak between the samples above 0 dB, are noted", () => {
  expect(notesOf({ short_lu: 2.34 })).toEqual(["ピークが先に届いたので、頼んだ LUFS より 2.3 LU 小さくなっています"]);
  expect(notesOf({ short_lu: 0.04 })).toEqual([]);
  expect(notesOf({ true_peak_db: 0.4 })).toHaveLength(1);
  // 値そのものが超えていれば、そちらの警告が言う。
  expect(notesOf({ true_peak_db: 0.4, samples_over_0db: 3 })).toEqual([]);
  expect(notesOf({ true_peak_db: 0 })).toEqual([]);
});

test("what was too short to measure is not told", () => {
  expect(told({ loudness_range: null })).toMatch(/· -10\.9 LUFS$/u);
  expect(told({ loudness_range: null, lufs: null })).toMatch(/dBTP\)$/u);
  const silence = { peak_db: null, rms_db: null, lufs: null, loudness_range: null, true_peak_db: null };
  expect(told(silence)).toMatch(/· 無音$/u);
});

const gained = (gain_db: number) => told({ gain_db });

test("the gain of a normalized export is told with its sign", () => {
  expect(gained(4.25)).toContain("LU) · ゲイン +4.3 dB");
  expect(gained(-2)).toContain("ゲイン -2.0 dB");
});

test("values above 0 dB are kept by f32 and clipped by the others, and the words say which", () => {
  const loud = report({ samples_over_0db: 12 });
  const [kept] = exportNews({ out: "/a.wav", format: "f32", report: loud }).warnings;
  expect(kept).toContain("12 個");
  expect(kept).toContain("そのまま入っています");
  for (const format of ["i24", "i16"] as const) {
    const [clipped] = exportNews({ out: "/a.wav", format, report: loud }).warnings;
    expect(clipped).toContain(format);
    expect(clipped).toContain("割れています");
  }
});

test("a cut end and sounds that were not ready are warned of", () => {
  const sample = { asset: 1, bytes: 1, form: "sound" as const, broken_samples: 0 };
  const samples: ExportReport["samples"] = [
    { ...sample, state: "ready" },
    { ...sample, asset: 2, state: "missing" },
  ];
  const { warnings } = exportNews({ out: "/a.wav", format: "i24", report: report({ cut_off_db: -16.08, samples }) });
  expect(warnings).toEqual(["終わりで音が切れています (-16.1 dB)", "使えない音が 1 個 (無音で書き出しました)"]);
});

const unready = (id: number, form: "sound" | "table") =>
  ({ asset: id, bytes: 1, form, broken_samples: 0, state: "over_budget" }) as const;

test("the sounds and tables that were left out are named, a few of them and each file once", () => {
  const assets = ["a.wav", "b.wav", "c.wav", "d.wav"].map((name, at) => asset(at + 1, name));
  const of = (samples: NonNullable<ExportReport["samples"]>) => {
    const answer = report({ samples });
    return exportNews({ out: "/a.wav", format: "i24", report: answer, ...namedIn(answer, assets) }).warnings;
  };
  expect(of([unready(2, "sound"), unready(2, "table"), { ...unready(1, "table"), state: "ready" }])).toEqual([
    "使えない音が 2 個 (無音で書き出しました): b.wav",
  ]);
  const [many] = of([1, 2, 3, 4].map((id) => unready(id, "table")));
  expect(many).toContain("4 個 (無音で書き出しました): a.wav、b.wav、c.wav など");
});

test("the sounds the window calls too large but the file has are named, and are not called silent", () => {
  const assets = ["a.wav", "b.wav"].map((name, at) => asset(at + 1, name));
  const answer = report({ samples: [{ ...unready(1, "sound"), state: "streamed" }, unready(2, "sound")] });
  const news = exportNews({ out: "/a.wav", format: "i24", report: answer, ...namedIn(answer, assets) });
  expect(news.notes).toContain("画面では上限を超えて鳴らない音 1 個も、少しずつ読んで入れました: a.wav");
  expect(news.warnings).toEqual(["使えない音が 1 個 (無音で書き出しました): b.wav"]);
});

const stem = (file: string, change: Partial<StemReport> = {}): StemReport => ({
  file: `${file}.wav`,
  track: 1,
  peak_db: -3,
  rms_db: -20,
  samples_over_0db: 0,
  lufs: -10.94,
  loudness_range: 6.21,
  true_peak_db: -2.88,
  ...change,
});
const stems = (files: StemReport[], mastered = false) => report({ stems: { mix: "00 Master.wav", files, mastered } });

test("stems are counted, and nothing more is said when all is well", () => {
  const fine = stems([stem("01 Kick"), stem("02 Bass")]);
  expect(exportNews({ out: "/music/night stems", format: "i24", report: fine })).toEqual({
    text: "night stems を書き出しました · ミックスとステム 2 本 · 1:04.5 · ピーク -3.2 dB (True Peak -2.9 dBTP) · -10.9 LUFS (幅 6.2 LU)",
    notes: [],
    warnings: [],
  });
});

test("the stems that went over 0 dB or were cut are named, a few of them, though the mix is fine", () => {
  const loud = ["01 A", "02 B", "03 C", "04 D", "05 E"].map((name) => stem(name, { samples_over_0db: 1 }));
  const files = [...loud, stem("06 F", { cut_off_db: -20 })];
  const [clipped, cut, ...none] = exportNews({ out: "/s", format: "i16", report: stems(files) }).warnings;
  expect(clipped).toBe("音が割れているステム: 01 A、02 B、03 C ほか 2 本 (i16 では、0 dB で切れます)");
  expect(cut).toBe("終わりで音が切れているステム: 06 F");
  expect(none).toEqual([]);
  const [kept] = exportNews({ out: "/s", format: "f32", report: stems(files) }).warnings;
  expect(kept).toContain("そのまま入っています");
});

test("with stems, what is said of the mix says so", () => {
  const both = { ...stems([stem("01 A")]), samples_over_0db: 2, cut_off_db: -30 };
  const { warnings } = exportNews({ out: "/s", format: "i24", report: both });
  expect(warnings).toHaveLength(2);
  expect(warnings.every((warning) => warning.startsWith("ミックス: "))).toBe(true);
});

test("silenced stems and a master that changes the sum are noted, not warned of", () => {
  const files = [
    stem("01 A", { silenced: "muted" }),
    stem("02 B", { silenced: "solo" }),
    stem("03 C"),
    stem("04 D", { silenced: "off" }),
  ];
  const { notes, warnings } = exportNews({ out: "/s", format: "f32", report: stems(files, true) });
  expect(notes).toEqual([
    "ミュート・オフ・ソロのために無音のステム: 01 A、02 B、04 D",
    "ステムを足しても、マスターの音量とデバイスのぶん、ミックスとは違います",
  ]);
  expect(warnings).toEqual([]);
});

test("an export that failed on the way says why", () => {
  expect(exportNews({ out: "/music/a.wav", why: "the disk is full" })).toEqual({
    text: "a.wav を書き出せませんでした",
    notes: [],
    warnings: ["the disk is full"],
  });
});

test.each([
  [0, "0:00.0"],
  [59.96, "1:00.0"],
  [600.04, "10:00.0"],
])("%d seconds are written as %s", (seconds, text) => {
  expect(formatLength(seconds)).toBe(text);
});
