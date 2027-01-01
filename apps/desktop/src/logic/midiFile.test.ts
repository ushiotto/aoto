import { describe, expect, it } from "vitest";
import {
  firstPlaceable,
  isMidiPath,
  midiName,
  midiOrder,
  midiRow,
  midiTiming,
  midiUnready,
  placedNews,
  writtenNews,
} from "./midiFile";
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
    expect(midiTiming(listing([]), false)).toBe("ファイルは 174.00 BPM、4/4。プロジェクトのテンポと拍子は変えません");
    expect(midiTiming(listing([], { tempos: 3, meter: null }), false)).toContain("174.00 BPM (途中で変わる)。");
    expect(midiTiming(listing([], { tempo: null, meter: null }), false)).toBeNull();
    expect(midiTiming(listing([]), true)).toContain("プロジェクトの拍子は変えません");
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
    expect([2, 3].map((own) => midiUnready(all, own, null))).toEqual([null, null]);
    expect(midiUnready(all, 1, null)).toContain("置けるノートがありません");
    expect(midiUnready(all, 4, null)).toContain("4097 個");
    // 1 つのチャンネルの数は、ここでは分からない。
    expect(midiUnready(all, 4, 10)).toBeNull();
    expect(midiUnready(all, null, null)).toBe("トラックを選んでください");
    expect(midiUnready(listing([]), null, null)).toBe("このファイルには、ノートがありません");
  });

  it("置いたあとも、入らなかったものを言う", () => {
    const placed = { track: 1, scene: 1, fit: { ...FIT, cut: 1 }, extras: ["program" as const], tempo_changes: 2 };
    expect(placedNews({ ...placed, tempo_changes: 0 }).notes).toEqual(["音色は入らない"]);
    expect(placedNews(placed)).toEqual({
      text: "12 ノートを置きました",
      notes: ["音色は入らない", "途中のテンポの変化 2 個は入れていない"],
      warnings: ["1 個は、クリップの終わりで切れる"],
    });
  });

  it("書いたあとも、書かなかったものを言う", () => {
    const written = { tracks: 2, notes: 30, nested: 0, sounds: 0, envelopes: 0 };
    const text = "a.mid を書き出しました · 2 トラック · 30 ノート";
    expect(writtenNews("/tmp/a.mid", written)).toEqual({ text, notes: [], warnings: [] });
    const lost = writtenNews("/tmp/a.mid", { ...written, nested: 3, sounds: 4, envelopes: 5 });
    expect(lost.notes).toEqual([
      "オーディオのクリップ 4 個は書いていない",
      "エンベロープと時間の線 5 本は書いていない",
    ]);
    expect(lost.warnings).toEqual(["同じ高さの長いノートと重なる 3 個は、読む側で長さが入れ替わる"]);
  });

  it("置く依頼は ID で指し、チャンネルは選んだときだけ書く", () => {
    const order = { path: "/tmp/a.mid", from: 2, track: { id: 10 }, scene: { id: 1 } };
    const at = { track: 10, scene: 1 };
    expect(midiOrder("/tmp/a.mid", { from: 2, channel: null, tempos: null }, at)).toEqual(order);
    expect(midiOrder("/tmp/a.mid", { from: 2, channel: 10, tempos: null }, at)).toEqual({ ...order, channel: 10 });
    const tempos = { from: "start" as const, at: 0 };
    expect(midiOrder("/tmp/a.mid", { from: 2, channel: null, tempos }, at)).toEqual({ ...order, tempos_at: 0 });
  });

  it("はじめの名前に、フォルダの区切りを入れない", () => {
    expect(["Riff", "a/b:c", " "].map((name) => midiName(name))).toEqual(["Riff.mid", "a-b-c.mid", "untitled.mid"]);
  });
});
