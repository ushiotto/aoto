// MIDI ファイルのトラックを選んで、空のスロットに置くこと。並べ方と、落とすものの言葉。DOM に依存しない。
import { fileName } from "./cli";
import type { ExportNews } from "./exportReport";
import { placedTempos, type TempoPlace } from "./midiTempos";
import { plain } from "./plainText";
import { noteName } from "./rollMath";
import { slotIds, type Slot } from "./slots";
import type { MidiExtra, MidiFit, MidiListing, MidiOrder, MidiPlaced, MidiTrack, MidiWritten } from "../types";

/** 読み書きのあとの知らせ。 */
export type MidiNews = ExportNews;

/** 名前が MIDI ファイルのものか (`.mid`・`.midi`)。 */
export const isMidiPath = (path: string): boolean => /\.midi?$/iu.test(path);

const EXTRAS: Readonly<Record<MidiExtra, string>> = {
  controller: "コントローラー",
  pitch_bend: "ピッチベンド",
  program: "音色",
  pressure: "プレッシャー",
};

/** 落ちるか切れるノートの数を、わけごとに。なければ空。 */
export const fitNotes = ({ late, empty, cut }: MidiFit): string[] => [
  ...(late === 0 ? [] : [`1,024 拍より先の ${String(late)} 個は入らない`]),
  ...(empty === 0 ? [] : [`長さ 0 の ${String(empty)} 個は入らない`]),
  ...(cut === 0 ? [] : [`${String(cut)} 個は、クリップの終わりで切れる`]),
];

/** クリップに入らない、ノートのほかのもの。なければ空。 */
export const extraNotes = (extras: readonly MidiExtra[]): string[] =>
  extras.length === 0 ? [] : [`${extras.map((own) => EXTRAS[own]).join("・")}は入らない`];

export interface MidiRow {
  number: number;
  name: string;
  /** ノートの数、長さ、音域、チャンネル。 */
  detail: string;
  /** 入らないもの。なければ空。 */
  notes: string[];
}

/** 一覧の 1 行。 */
export function midiRow({ number, name, fit, beats, low, high, channels, extras }: MidiTrack): MidiRow {
  const range = low === high ? noteName(low) : `${noteName(low)}–${noteName(high)}`;
  return {
    number,
    name: name === "" ? `トラック ${String(number)}` : plain(name),
    detail: [`${String(fit.notes)} ノート`, `${String(beats)} 拍`, range, `ch ${channels.join(", ")}`].join(" · "),
    notes: [...fitNotes(fit), ...extraNotes(extras)],
  };
}

/** ファイルのテンポと拍子。プロジェクトのもので変えないもの (`paced` なら、拍子だけ) も言う。なければ null。 */
export function midiTiming({ tempo, tempos, meter, meters }: MidiListing, paced: boolean): string | null {
  const parts = [
    ...(tempo === null ? [] : [`${tempo.toFixed(2)} BPM${tempos > 1 ? " (途中で変わる)" : ""}`]),
    ...(meter === null ? [] : [`${meter.join("/")}${meters > 1 ? " (途中で変わる)" : ""}`]),
  ];
  return parts.length === 0
    ? null
    : `ファイルは ${parts.join("、")}。プロジェクトの${paced ? "" : "テンポと"}拍子は変えません`;
}

/** 置けるノートのある、はじめのトラック。 */
export const firstPlaceable = ({ tracks }: MidiListing): number | null =>
  tracks.find(({ fit }) => fit.notes > 0)?.number ?? null;

/** 選んだトラックを置けないわけ。置けるなら null。 */
export function midiUnready({ tracks }: MidiListing, chosen: number | null, channel: number | null): string | null {
  if (tracks.length === 0) return "このファイルには、ノートがありません";
  const track = tracks.find(({ number }) => number === chosen);
  if (track === undefined) return "トラックを選んでください";
  if (track.fit.notes === 0) return "このトラックには、置けるノートがありません";
  // 数は、すべてのチャンネルのもの。1 つにしぼったときの数は、アプリが確かめる。
  return channel === null && track.fit.notes > MOST_NOTES
    ? `ノートが多すぎます (${String(track.fit.notes)} 個。1 つのクリップは 4,096 個まで)`
    : null;
}

/** クリップ 1 つのノートの上限。超えたものは、アプリも断る。 */
const MOST_NOTES = 4_096;

const leftOut = (changes: number): string[] =>
  changes === 0 ? [] : [`途中のテンポの変化 ${String(changes)} 個は入れていない`];

/** 置いたあとの知らせ。 */
export const placedNews = ({ fit, extras, tempo_changes: changes, tempos }: MidiPlaced): MidiNews => ({
  text: `${String(fit.notes)} ノートを置きました`,
  notes: [...extraNotes(extras), ...(tempos === undefined ? leftOut(changes) : placedTempos(tempos))],
  warnings: fitNotes(fit),
});

/** 書き出したあとの知らせ。 */
export const writtenNews = (out: string, { tracks, notes, nested, sounds, envelopes }: MidiWritten): MidiNews => ({
  text: `${plain(fileName(out))} を書き出しました · ${String(tracks)} トラック · ${String(notes)} ノート`,
  notes: [
    ...(sounds === 0 ? [] : [`オーディオのクリップ ${String(sounds)} 個は書いていない`]),
    ...(envelopes === 0 ? [] : [`エンベロープと時間の線 ${String(envelopes)} 本は書いていない`]),
  ],
  warnings: nested === 0 ? [] : [`同じ高さの長いノートと重なる ${String(nested)} 個は、読む側で長さが入れ替わる`],
});

/** ダイアログで選んだもの。 */
export interface MidiChosen {
  from: number;
  channel: number | null;
  tempos: TempoPlace | null;
}

/** 置く依頼の中身。画面は、いつも ID で指す。 */
export const midiOrder = (path: string, { from, channel, tempos }: MidiChosen, at: Slot): MidiOrder => ({
  path,
  from,
  ...(channel !== null && { channel }),
  ...slotIds(at),
  ...(tempos !== null && { tempos_at: tempos.at }),
});

/** 書き出すときに、はじめに見せる名前。`name` は、クリップか曲の名前。 */
export const midiName = (name: string): string => `${name.replaceAll(/[/:]/gu, "-").trim() || "untitled"}.mid`;
