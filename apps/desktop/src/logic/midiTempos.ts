// MIDI ファイルの途中のテンポの変化を、曲に置くか、どこからか。置く前に言うこと。DOM に依存しない。
import { LIMITS } from "../parameters";
import type { MidiTempos, MidiTemposPlaced, Project } from "../types";
import { ticksOf } from "./lanePoints";
import { appText } from "./refusals/app";
import { shortTempo } from "./songPace";
import { bpmAt, tempoChangesOf, tempoOf } from "./songTempo";
import { barHolding, meterOf } from "./timed";
import { formatPosition } from "./transport";

/** ファイルの頭を合わせるところ。`at` は曲の頭からの拍で、選んだときに決まる: 再生位置が進んでも、動かない。 */
export interface TempoPlace {
  from: "start" | "bar";
  at: number;
}

const FROM_START: TempoPlace = { from: "start", at: 0 };
const LEFT_OUT = "out";

/** 選んだもの。`beats` は、選んだときの再生位置。null なら、置かない。 */
export function pickedPlace(value: string, project: Project, beats: number): TempoPlace | null {
  if (value === LEFT_OUT) return null;
  return value === "bar" ? { from: "bar", at: barHolding(meterOf(project), beats).start } : FROM_START;
}

const barOf = (project: Project, { at }: TempoPlace): string =>
  `${String(barHolding(meterOf(project), at).bar)} 小節め`;

/** 選ぶ欄の中身。 */
export const placeOptions = (project: Project, place: TempoPlace | null) => ({
  value: place?.from ?? LEFT_OUT,
  options: [
    { value: LEFT_OUT, label: "入れない" },
    { value: "start", label: "曲の頭から" },
    { value: "bar", label: place?.from === "bar" ? `${barOf(project, place)}から` : "再生位置の小節から" },
  ],
});

/** 置けないわけ。置けるなら null。 */
export const whyNoTempos = ({ refused }: MidiTempos): string | null =>
  refused === undefined ? null : appText(refused);

/** そこから置くと、曲の変化がどうなるか。 */
export interface Met {
  /** 置き換わる数。 */
  replaced: number;
  /** ファイルの終わりか、そのすぐあと (並べて置けない近さ) にあって、残るものがあるか。その手前になる、ファイルの変化は入らない。 */
  near: boolean;
  /** 置けないなら、そのわけ。 */
  why: string | null;
}

/** `at` から置くと、曲の変化がどうなるか。アプリと同じ数え方 (src/test/rules/fileTempos.ts と突き合わせる)。 */
export function metTempos(project: Project, { beats, changes }: MidiTempos, at: number): Met {
  const [from, close] = [ticksOf(at), ticksOf(LIMITS.tempo_stretch_beats)];
  const to = from + ticksOf(beats);
  const own = tempoChangesOf(project).map((one) => ticksOf(one.at));
  const kept = own.filter((one) => one < from || one >= to);
  const near = kept.some((one) => one >= to && one < to + close);
  const before = tempoChangesOf(project).findLast((one) => ticksOf(one.at) < from)?.at ?? 0;
  const found = changes + (from > 0 ? 1 : 0);
  const met = { replaced: own.length - kept.length, near };
  // 確かめる順も、アプリと同じ。`near` のときは、入らない変化の分だけ少なく済むことがあり、数えられないので、アプリに任せる。
  if (!near && found + kept.length > LIMITS.tempo_changes)
    return { ...met, why: appText({ name: "too_many_midi_tempos", of: { found, others: kept.length } }) };
  if (from > 0 && from - ticksOf(before) < close) {
    const there = before === 0 ? "曲の頭" : `曲の ${formatPosition(before, meterOf(project))} にあるテンポの変化`;
    return { ...met, why: `${there}に近すぎるので、ここからは入れられません。入れなければ、ノートは置けます` };
  }
  return { ...met, why: null };
}

/** 置く前に言うこと: そこでのテンポ、置く数、置き換わるもの。置けないところなら、そのわけだけ。 */
export function tempoNotes(project: Project, changes: MidiTempos, place: TempoPlace): string[] {
  const { first, written, changes: count, merged } = changes;
  const { replaced, near, why } = metTempos(project, changes, place.at);
  if (why !== null) return [why];
  const now = shortTempo(bpmAt(tempoOf(project), place.at));
  const source = written ? "" : " (ファイルに書いていないので、MIDI ファイルの決まりの値)";
  return [
    `${barOf(project, place)}で、いまの ${now} BPM が ${shortTempo(first)} BPM になります${source}`,
    `そのあとに、変化を ${String(count)} 個置きます${merged === 0 ? "" : ` (近すぎる ${String(merged)} 個は、時間が変わらないようにまとめます)`}`,
    ...(replaced === 0 ? [] : [`ファイルの長さのあいだにある、曲の変化 ${String(replaced)} 個は置き換わります`]),
    ...(near ? ["ファイルの終わりにある曲の変化は残り、そのすぐ手前になるファイルの変化は入りません"] : []),
    "クリップは、曲には並びません。合わせて聞くには、曲の同じ位置に並べてください",
  ];
}

/** 置いたあとの知らせ。 */
export const placedTempos = ({ at, first, placed, merged, replaced }: MidiTemposPlaced): string[] => [
  // 曲の頭のほかでは、`placed` に、そこでの変化も入っている。
  `テンポを ${shortTempo(first)} BPM にして、そのあとに変化を ${String(Math.max(0, at > 0 ? placed - 1 : placed))} 個置いた`,
  ...(merged === 0 ? [] : [`近すぎる変化 ${String(merged)} 個はまとめた`]),
  ...(replaced === 0 ? [] : [`曲にあった変化 ${String(replaced)} 個は置き換えた`]),
];
