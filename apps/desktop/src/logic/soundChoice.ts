// 見つけた音の一覧で、いま選んでいる 1 つ。並びの番号ではなく、場所 (`path`) と、見ていた中身のしるし (`seen`) で覚える:
// 一覧が作り直されても同じ音を指し続け、ファイルが替わっていたら、別の音を黙って指さずに、そう言う。
import type { SoundEntry } from "../types";
import type { Chosen, SoundList } from "./soundPages";
import { isListed, ROW_HEIGHT } from "./sounds";

/** 選んでいる音の、いまの一覧でのこと。 */
export interface Choice {
  sound: SoundEntry;
  at: number;
  /**
   * `here`: 一覧にある。`unread`: 一覧をそこまで読み直していない (待てば決まる)。`unlisted`: 一覧を読めなかった (待っても決まらない)。
   *`changed`: 同じ場所の、別の中身になった。
   * `gone`: 読み直した一覧の、読んであるところにない。前に音が増えてうしろへずれただけなら、そこまで読めば `here` に戻る。
   */
  state: "here" | "unread" | "unlisted" | "changed" | "gone";
}

/** 一覧の `at` 番めを選ぶ。まだ読んでいなければ null。 */
export function chosenAt(list: SoundList, at: number): Chosen | null {
  const sound = isListed(list) ? list.sounds[at] : undefined;
  return sound === undefined ? null : { sound, at };
}

/** `chosen` の、いまの一覧でのこと。 */
export function choiceIn(list: SoundList, chosen: Chosen | null): Choice | null {
  if (chosen === null) return null;
  const { sound, at } = chosen;
  const isSame = ({ path }: SoundEntry) => path === sound.path;
  const { sounds } = list;
  const before = sounds[at];
  const now = before !== undefined && isSame(before) ? at : sounds.findIndex((one) => isSame(one));
  const found = sounds[now];
  if (found !== undefined) return { sound: found, at: now, state: found.seen === sound.seen ? "here" : "changed" };
  const read = sounds.length > at || (list.state === "settled" && sounds.length >= list.matched);
  if (read) return { sound, at, state: "gone" };
  return { sound, at, state: typeof list.state === "object" ? "unlisted" : "unread" };
}

/** 選んでいたものが使えなくなったわけ。使えるなら null。 */
export function lostText({ state }: Choice): string | null {
  if (state === "changed") return "調べ直したら、ファイルの中身が変わっていました。もう 1 度選んでください";
  if (state === "unlisted") return "一覧を読めないので、使えるか分かりません。もう 1 度探してください";
  return state === "gone" ? "選んでいた音は、読み直した一覧に見つかりません" : null;
}

/** 選んでいるものから `by` だけ動かした番号。まだ選んでいなければ、はじめのもの。読んであるところの端で止まる。 */
export const moved = ({ sounds }: SoundList, choice: Choice | null, by: number): number =>
  Math.max(0, Math.min(sounds.length - 1, choice === null ? 0 : choice.at + by));

/** 高さ `room` の一覧の、1 ページの行の数。前のページの端の 1 行を残す。 */
export const pageOf = (room: number): number => Math.max(1, Math.floor(room / ROW_HEIGHT) - 1);

/** `at` 番めの行が見えるように、一覧を送る位置。いま `top` で見えていれば、動かさない。 */
export function scrollFor(at: number, top: number, room: number): number {
  const from = at * ROW_HEIGHT;
  return Math.max(from + ROW_HEIGHT - room, Math.min(from, top));
}
