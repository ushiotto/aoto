// MIDI ファイルのトラックを選んで、空のスロットに置くこと。並べ方と、落とすものの言葉。DOM に依存しない。
import { plain } from "./plainText";
import { noteName } from "./rollMath";
import type { MidiExtra, MidiFit, MidiListing, MidiPlaced, MidiTrack } from "../types";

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

/** ファイルのテンポと拍子。プロジェクトのものは変えないので、そう言う。なければ null。 */
export function midiTiming({ tempo, tempos, meter, meters }: MidiListing): string | null {
  const parts = [
    ...(tempo === null ? [] : [`${tempo.toFixed(2)} BPM${tempos > 1 ? " (途中で変わる)" : ""}`]),
    ...(meter === null ? [] : [`${meter.join("/")}${meters > 1 ? " (途中で変わる)" : ""}`]),
  ];
  return parts.length === 0 ? null : `ファイルは ${parts.join("、")}。プロジェクトのテンポと拍子は変えません`;
}

/** 置けるノートのある、はじめのトラック。 */
export const firstPlaceable = ({ tracks }: MidiListing): number | null =>
  tracks.find(({ fit }) => fit.notes > 0)?.number ?? null;

/** 選んだトラックを置けないわけ。置けるなら null。 */
export function midiUnready({ tracks }: MidiListing, chosen: number | null): string | null {
  if (tracks.length === 0) return "このファイルには、ノートがありません";
  const track = tracks.find(({ number }) => number === chosen);
  if (track === undefined) return "トラックを選んでください";
  if (track.fit.notes === 0) return "このトラックには、置けるノートがありません";
  return track.fit.notes > MOST_NOTES
    ? `ノートが多すぎます (${String(track.fit.notes)} 個。1 つのクリップは 4,096 個まで)`
    : null;
}

/** クリップ 1 つのノートの上限。超えたものは、アプリも断る。 */
const MOST_NOTES = 4_096;

/** 置いたあとの 1 行。 */
export const midiPlacedText = ({ fit, extras }: MidiPlaced): string =>
  [`${String(fit.notes)} ノートを置きました`, ...fitNotes(fit), ...extraNotes(extras)].join("。");
