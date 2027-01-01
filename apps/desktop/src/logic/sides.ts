// 画面の右の 2 つの欄: 音を探す欄と、トラックかマスターの欄。窓が広ければ並べ、狭ければ代わりばんこに出す。DOM に依存しない。
import type { HostId } from "./slots";

/**
 * 2 つを並べる、いちばん狭い窓の幅 (CSS ピクセル)。トラックが 4 本とシーンの列が欠けずに残り、左に残る幅は、幅 1280 px の窓で欄を 1 つ
 * 開いたとき (src/styles/ の `width < 1280px` が効きはじめる手前) より狭くならない。書くのはここだけ: CSS は、出ている欄を並べるだけ。
 */
export const WIDE_FROM = 1660;

export type Side = "browser" | "chain";

/** 右の欄の、開いているもの。画面だけの状態。 */
export interface Sides {
  /** 音を探す欄を開いているか。文書が替わっても、開いたまま。 */
  browser: boolean;
  /** 窓が、2 つを並べられる幅か。狭ければ、開いているのは、どちらか 1 つ。 */
  wide: boolean;
  /** あとから開いたほう。 */
  front: Side;
}
export const NO_SIDES: Sides = { browser: false, wide: false, front: "chain" };

/** 音を探す欄を開け閉めする知らせと、窓の幅が境を越えた知らせ。`keep` は、フォーカスのあるほうか、1 つしか出ていなければ、それ。 */
export type SideNotice = { kind: "browser"; open: boolean } | { kind: "wide"; wide: boolean; keep: Side | null };

type Held = Sides & { chain: HostId | null };

/** トラックかマスターの欄を開いた・閉じたあと。 */
export const chainShown = <S extends Held>(state: S): S =>
  state.chain === null ? state : { ...state, front: "chain", browser: state.wide && state.browser };

/**
 * 知らせのあとの欄。狭くなったら、フォーカスのあるほうを、どちらにもなければ、あとから開いたほうを残す。もう片方は、ほんとうに閉じる:
 * 広げても、ひとりでには戻らない。
 */
export function sided<S extends Held>(state: S, event: SideNotice): S {
  const { chain, browser, front, wide } = state;
  if (event.kind === "browser")
    return event.open
      ? { ...state, browser: true, front: "browser", chain: wide ? chain : null }
      : { ...state, browser: false };
  if (event.wide === wide) return state;
  const now = { ...state, wide: event.wide };
  if (event.wide || chain === null || !browser) return now;
  return (event.keep ?? front) === "chain" ? { ...now, browser: false } : { ...now, chain: null };
}
