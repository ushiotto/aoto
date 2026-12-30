// 音を探す欄の、いまの状態。探す言葉、フォルダと索引、読めた一覧、頼んでいるページを 1 つの値で持ち、出来事 1 つずつで進める。
//
// 読めた一覧も、頼んだ依頼も、どの言葉の、何回目の探し直し (`edition`) のものかを持つ。言葉が変わる・フォルダか索引が変わる・
// 続きを頼んだら索引が変わっていた (`stale`) ときは、回を進める: 前の回への答えは、通っても断られても、何も変えない。
// 画面に出すのは、いつも {@link listOf} が決める 1 つの状態。
import { UNFILTERED, type SoundFilter } from "./soundFilter";
import type { SoundCursor, SoundEntry, SoundReport } from "../types";

/** どの言葉と絞り方の、何回目の探し直しか。 */
interface Turn {
  words: string;
  /** 替えるたびに、別のもの (同じものかは、`===` で見る)。 */
  filter: SoundFilter;
  edition: number;
}

/** 読めたところまで。1 つの索引の、はじめから、すき間なく並ぶ。 */
interface Pages extends Turn {
  sounds: readonly SoundEntry[];
  /** 読んでいないものも合わせた数。 */
  matched: number;
  next: SoundCursor | undefined;
}

/** ページ 1 つの依頼。 */
export interface Asking extends Turn {
  /** 前のページの続きの印。はじめのページなら undefined。 */
  after: SoundCursor | undefined;
  /** 欄がひとりでに読む。下の帯の、利用者の操作の行に触らない。 */
  quiet: boolean;
}

export interface Shelf extends Turn {
  report: SoundReport | null;
  /** 欄が出ているか。出ていなければ、何も頼まない。 */
  open: boolean;
  /** 打ってから、まだ頼んでいない。 */
  typed: boolean;
  /** 上から何個まで、読んであるようにするか。 */
  needed: number;
  pages: Pages | null;
  asking: Asking | null;
  /** 次を頼まないわけ: 探せなかった。 */
  halt: { why: string } | null;
}

export const SHELF: Shelf = {
  words: "",
  filter: UNFILTERED,
  edition: 0,
  report: null,
  open: false,
  typed: false,
  needed: 0,
  pages: null,
  asking: null,
  halt: null,
};

/** 依頼への答え。 */
export type SoundAnswer =
  | { kind: "page"; report: SoundReport; page: NonNullable<SoundReport["page"]> }
  | { kind: "stale" | "failed"; why: string };

export type ShelfEvent =
  | { kind: "opened" | "closed" | "changed" }
  | { kind: "typed"; words: string }
  | { kind: "filtered"; filter: SoundFilter }
  | { kind: "needed"; rows: number }
  /** フォルダの操作の答えにある、フォルダと索引の状態。 */
  | { kind: "heard"; report: SoundReport }
  | { kind: "asked"; asking: Asking }
  | { kind: "answered"; answer: SoundAnswer };

const isOf = (one: Turn, { words, filter, edition }: Turn) =>
  one.words === words && one.filter === filter && one.edition === edition;

/** 答えを待っている依頼の、答えが要らなくなったか (前の回のもの)。 */
export const isUnwanted = (shelf: Shelf): boolean => shelf.asking !== null && !isOf(shelf.asking, shelf);

/** 次に頼むページ。無ければ null。 */
export function nextPage(shelf: Shelf): Asking | null {
  const { words, filter, edition, open, typed, pages, needed } = shelf;
  if (!open || shelf.asking !== null || shelf.halt !== null) return null;
  if (pages === null || !isOf(pages, shelf)) return { words, filter, edition, after: undefined, quiet: !typed };
  if (pages.next === undefined || pages.sounds.length >= needed) return null;
  return { words, filter, edition, after: pages.next, quiet: true };
}

/** はじめから探し直す。 */
const anew = (shelf: Shelf): Shelf => ({ ...shelf, edition: shelf.edition + 1, halt: null });

function answered(shelf: Shelf, answer: SoundAnswer): Shelf {
  const { asking } = shelf;
  const free = { ...shelf, asking: null };
  if (asking === null || !isOf(asking, shelf)) return free;
  if (answer.kind === "page") {
    const { sounds, matched, next } = answer.page;
    const before = asking.after === undefined ? [] : (shelf.pages?.sounds ?? []);
    const { words, filter, edition } = asking;
    return {
      ...free,
      report: answer.report,
      pages: { words, filter, edition, matched, next, sounds: [...before, ...sounds] },
    };
  }
  if (answer.kind === "stale" && asking.after !== undefined) return anew(free);
  if (!shelf.open) return free;
  return { ...free, halt: { why: answer.why } };
}

export function shelfReducer(shelf: Shelf, event: ShelfEvent): Shelf {
  switch (event.kind) {
    case "opened":
      return { ...anew(shelf), open: true };
    case "closed":
      return { ...shelf, open: false, typed: false, halt: null };
    case "typed":
      return { ...anew(shelf), words: event.words, typed: true };
    case "filtered":
      return { ...anew(shelf), filter: event.filter, typed: true };
    case "changed":
      return anew(shelf);
    case "heard":
      return { ...anew(shelf), report: event.report };
    case "needed":
      return { ...shelf, needed: event.rows };
    case "asked":
      return { ...shelf, typed: false, asking: event.asking };
    case "answered":
      return answered(shelf, event.answer);
    default:
      return event satisfies never;
  }
}

/** 画面に出すもの。`state` は、いつも 1 つ。`sounds` と `matched` は、いつも、欄にある言葉 `words` と絞り方 `filter` のもの。 */
export interface SoundList {
  /** 見るフォルダと、索引の状態。まだ読めていなければ null。 */
  report: SoundReport | null;
  words: string;
  filter: SoundFilter;
  sounds: readonly SoundEntry[];
  matched: number;
  state: "asking" | "settled" | { why: string };
}

/**
 * 同じ言葉と絞り方で探し直しているあいだは、前の一覧を残す。何も無かったことは、探し終えるまで言わない。探し直せなければ、前の一覧は出さない:
 * 変わったあとのものに見えてしまう (続きだけを読めなかったなら、読めたところまでは、いまのもの)。
 */
export function listOf(shelf: Shelf): SoundList {
  const { report, words, filter, halt } = shelf;
  const old = shelf.pages;
  const pages = old?.words === words && old.filter === filter && (halt === null || isOf(old, shelf)) ? old : null;
  const settled = pages !== null && (pages.matched > 0 || isOf(pages, shelf));
  const state = halt ?? (settled ? "settled" : "asking");
  return { report, words, filter, sounds: pages?.sounds ?? [], matched: pages?.matched ?? 0, state };
}

/** 一覧で選んだ音と、選んだときのこと (いまの一覧でのことは src/logic/soundChoice.ts)。`at` は、そのときの並びの番号 (0 始まり)。 */
export interface Chosen {
  sound: SoundEntry;
  at: number;
}
