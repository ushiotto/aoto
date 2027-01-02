// ドラムのパッドの 4×4: どのノートが見えていて、どのマスを選んでいて、マスに何を書くか。DOM に依存しない。
//
// 1 マスは、パッドではなくノート 1 つ。空のマスも選べ (そこに足す)、強さで分けた何枚かは、1 マスに重なる。
import type { Pad, PadId, Project, SampleStatus, Track, View } from "../types";
import { exitOf, type Exit } from "./padExits";
import { knownPads, type Kit } from "./pads";
import { plain } from "./plainText";
import { noteName } from "./rollMath";
import { assetOf } from "./sampler";
import { stateOf } from "./sampleState";

const SIDE = 4;
export const CELLS = SIDE * SIDE;
/** ふつうのキットの、いちばん低い音 (C1)。はじめは、ここから 16 個が見える。 */
export const FIRST_NOTE = 36;
const LAST_START = 128 - CELLS;
/** 見えるところの下端になるノート。16 個ずつ動き、両端は 0 と 127 に着く。 */
const STARTS = [0, 4, 20, 36, 52, 68, 84, 100, LAST_START] as const;

/** 選んでいるところ: ノートと、その中のパッド (強さで分けたもののどれか)。パッドがなければ、空のマス。 */
export interface PadChoice {
  track: number;
  note: number;
  pad: number | null;
}

/** 見えるところを、上 (1) か下 (-1) へ 16 個動かす。もう動けなければ、同じところ。 */
export function shiftPads(lowest: number, by: 1 | -1): number {
  const next = by === 1 ? STARTS.find((start) => start > lowest) : STARTS.findLast((start) => start < lowest);
  return next ?? lowest;
}

/** `note` が見える下端。いま見えていれば、動かさない。 */
export function lowestFor(note: number, lowest: number): number {
  if (note >= lowest && note < lowest + CELLS) return lowest;
  return STARTS.findLast((start) => start <= note) ?? 0;
}

export type Arrow = "left" | "right" | "up" | "down";
const STEPS: Readonly<Record<Arrow, number>> = { left: -1, right: 1, up: SIDE, down: -SIDE };
/** 矢印で移る先のノート。いちばん下のノートは左下なので、上は 4 つ高い。端の外なら、動かない。 */
export function noteToward(note: number, arrow: Arrow): number {
  const next = note + STEPS[arrow];
  return next < 0 || next > 127 ? note : next;
}

/** ノート `note` のパッド (弱い順)。 */
export const layersOn = (track: Kit, note: number): Pad[] =>
  knownPads(track)
    .filter((pad) => pad.note === note)
    .toSorted((a, b) => a.low - b.low);

/** そのマスで選ぶパッド。`pad` がそこにもう無ければ、いちばん弱いもの。 */
export const chosenOn = (track: Kit, { note, pad }: Pick<PadChoice, "note" | "pad">): Pad | null => {
  const layers = layersOn(track, note);
  return layers.find(({ id }) => id === pad) ?? layers.at(0) ?? null;
};

/** パッドの名前: 付けた名前、なければ音の名前、どちらもなければノート。 */
export const padName = (project: Project, pad: Pad): string =>
  plain(pad.name || (assetOf(project, pad.sample)?.source.name ?? noteName(pad.note)));

/** ノートと名前 (`C1 Kick`)。 */
export const padLabel = (project: Project, pad: Pad): string => `${noteName(pad.note)} ${padName(project, pad)}`;

/** 音の読み込みの状態を、マスに出す短い言葉。鳴らせるなら null。詳しいことは、選ぶと下に出る (src/logic/sampleState.ts)。 */
const STATES: Readonly<Record<SampleStatus, string | null>> = {
  ready: null,
  streamed: null,
  loading: "読み込み中",
  waiting: "読み込み中",
  missing: "見つからない",
  damaged: "読めない",
  unreadable: "読めない",
  over_budget: "上限を超えた",
  no_memory: "メモリ不足",
};

type Seen = Pick<View, "project" | "samples">;

/** 鳴らないわけ。鳴るなら null。 */
export function padTrouble(view: Seen, pad: Pad): string | null {
  if (pad.pad_mute === "enabled") return "ミュート";
  if (pad.sample === null) return "音なし";
  const state = stateOf(view, pad.sample);
  return state === undefined ? null : STATES[state.state];
}

/** 強さの範囲。1 枚で全部を受けるなら null。 */
export const strengthText = ({ low, high }: Pick<Pad, "low" | "high">): string | null =>
  low === 1 && high === 127 ? null : `強さ ${low}–${high}`;

export interface PadCell {
  /** 見えているパッド。空なら null。 */
  pad: PadId | null;
  note: number;
  /** `C1` */
  key: string;
  /** 空のマスなら null。 */
  name: string | null;
  /** 止めあう組。なければ 0。 */
  group: number;
  /** 名指しした出口の、短い言葉。なければ null。 */
  exit: string | null;
  trouble: string | null;
  /** 重なっている枚数。 */
  layers: number;
  chosen: boolean;
  /** 読み上げる言葉。 */
  words: string;
}

const exitWords = ({ name, resting }: Exit): string => (resting ? `出口 ${name} は休み` : `出口 ${name}`);

/** 見えている 16 マス。描く順 (上の段から、左から右)。いちばん低いノートが左下。 */
export function cellsOf(view: Seen, track: Kit, lowest: number, choice: PadChoice | null): PadCell[] {
  const cells: PadCell[] = [];
  for (let row = SIDE - 1; row >= 0; row -= 1)
    for (let column = 0; column < SIDE; column += 1) {
      const note = lowest + row * SIDE + column;
      const mine = choice?.track === track.id && choice.note === note;
      const pad = chosenOn(track, { note, pad: mine ? choice.pad : null });
      const layers = layersOn(track, note).length;
      const key = noteName(note);
      const name = pad && padName(view.project, pad);
      const trouble = pad && padTrouble(view, pad);
      const group = pad?.pad_choke ?? 0;
      const exit = pad && exitOf(track, pad);
      const said = [
        name ?? "空",
        ...(group === 0 ? [] : [`組 ${group}`]),
        ...(exit === null ? [] : [exitWords(exit)]),
        ...(trouble === null ? [] : [trouble]),
        ...(layers > 1 ? [`${layers} 枚`] : []),
      ];
      cells.push({
        pad: pad?.id ?? null,
        note,
        key,
        name,
        group,
        exit: exit && `→${exit.number}${exit.resting ? " 休み" : ""}`,
        trouble,
        layers,
        chosen: mine,
        words: `${key} ${said.join("、")}`,
      });
    }
  return cells;
}

/** 見えていないところにあるパッドの枚数。 */
export function padsOutside(track: Kit, lowest: number): { below: number; above: number } {
  const notes = knownPads(track).map(({ note }) => note);
  return {
    below: notes.filter((note) => note < lowest).length,
    above: notes.filter((note) => note >= lowest + CELLS).length,
  };
}

/** 選んでいるところが、まだあるか。パッドが消えても、マスは選んだまま (フォーカスもそこに残る)。 */
export const liveChoice = (choice: PadChoice, track: Track | null): PadChoice | null =>
  track?.id === choice.track ? choice : null;

/** 打った文字 (0〜127 か 1〜127 の数) を、ノートか、強さの端にしたもの。読めない・範囲が逆になる・変わらないなら null。 */
export function readKeys(
  { note, low, high }: Pick<Pad, "note" | "low" | "high">,
  part: "note" | "low" | "high",
  typed: string,
): Pick<Pad, "note" | "low" | "high"> | null {
  if (!/^\d{1,3}$/u.test(typed.trim())) return null;
  const value = Number(typed);
  const next = { note, low, high, [part]: value };
  const isRead = value <= 127 && next.low >= 1 && next.low <= next.high;
  return isRead && value !== { note, low, high }[part] ? next : null;
}
