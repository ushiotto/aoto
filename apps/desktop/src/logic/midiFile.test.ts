import { describe, expect, it } from "vitest";
import { firstPlaceable, isMidiPath, midiPlacedText, midiRow, midiTiming, midiUnready } from "./midiFile";
import type { MidiListing, MidiTrack } from "../types";

const FIT = { notes: 12, late: 0, empty: 0, cut: 0 };
const track = (change: Partial<MidiTrack> = {}): MidiTrack => ({
  number: 2,
  name: "Bass",
  fit: FIT,
  beats: 16,
  low: 36,
  high: 60,
  channels: [1],
  extras: [],
  ...change,
});
const listing = (tracks: MidiTrack[], change: Partial<MidiListing> = {}): MidiListing => ({
  tracks,
  more: 0,
  tempo: 174,
  tempos: 1,
  meter: [4, 4],
  meters: 1,
  ...change,
});

describe("MIDI ファイルのトラック", () => {
  it("名前で見分ける", () => {
    expect(["a.mid", "B.MIDI", "a.wav", "mid"].map((path) => isMidiPath(path))).toEqual([true, true, false, false]);
  });

  it("1 行に、数・長さ・音域・チャンネルと、入らないものを言う", () => {
    expect(midiRow(track())).toEqual({
      number: 2,
      name: "Bass",
      detail: "12 ノート · 16 拍 · C1–C3 · ch 1",
      notes: [],
    });
    const fit = { notes: 1, late: 2, empty: 3, cut: 4 };
    const row = midiRow(track({ name: "", low: 60, channels: [1, 10], fit, extras: ["pitch_bend", "program"] }));
    expect(row).toMatchObject({ name: "トラック 2", detail: "1 ノート · 16 拍 · C3 · ch 1, 10" });
    expect(row.notes).toEqual([
      "1,024 拍より先の 2 個は入らない",
      "長さ 0 の 3 個は入らない",
      "4 個は、クリップの終わりで切れる",
      "ピッチベンド・音色は入らない",
    ]);
  });

  it("テンポと拍子は、見せるだけ", () => {
    expect(midiTiming(listing([]))).toBe("ファイルは 174.00 BPM、4/4。プロジェクトのテンポと拍子は変えません");
    expect(midiTiming(listing([], { tempos: 3, meter: null }))).toContain("174.00 BPM (途中で変わる)。");
    expect(midiTiming(listing([], { tempo: null, meter: null }))).toBeNull();
  });

  it("はじめに選ぶのは、置けるノートのあるトラック", () => {
    const none = track({ number: 1, fit: { ...FIT, notes: 0, late: 5 } });
    expect(firstPlaceable(listing([none, track()]))).toBe(2);
    expect(firstPlaceable(listing([none]))).toBeNull();
  });

  it("置けないわけを、押す前に言う", () => {
    const none = track({ number: 1, fit: { ...FIT, notes: 0 } });
    const full = track({ number: 3, fit: { ...FIT, notes: 4_096 } });
    const many = track({ number: 4, fit: { ...FIT, notes: 4_097 } });
    const all = listing([none, track(), full, many]);
    expect([2, 3].map((own) => midiUnready(all, own))).toEqual([null, null]);
    expect(midiUnready(all, 1)).toContain("置けるノートがありません");
    expect(midiUnready(all, 4)).toContain("4097 個");
    expect(midiUnready(all, null)).toBe("トラックを選んでください");
    expect(midiUnready(listing([]), null)).toBe("このファイルには、ノートがありません");
  });

  it("置いたあとも、入らなかったものを言う", () => {
    const placed = { track: 1, scene: 1, fit: { ...FIT, cut: 1 }, extras: [] };
    expect(midiPlacedText(placed)).toBe("12 ノートを置きました。1 個は、クリップの終わりで切れる");
  });
});
