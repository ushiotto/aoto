import { useEffect } from "react";
import { AREA_ATTRIBUTE } from "../logic/keyFocus";
import { WIDE_FROM, type Side, type SideNotice } from "../logic/sides";

const WIDE_WINDOW = `(min-width: ${String(WIDE_FROM)}px)`;

/** 音を探す欄に付ける。トラックの欄は、キーの効く場所の名前で分かる。 */
export const BROWSER_SIDE = { "data-side": "browser" } as const;
const SIDES = { browser: "[data-side=browser]", chain: `[${AREA_ATTRIBUTE}=chain]` } as const;
const ALL: readonly Side[] = ["browser", "chain"];

/** 残す欄: フォーカスのあるほう。持ち主の消えた欄は、開いていても出ていないので、出ているほう。決まらなければ null。 */
function kept(): Side | null {
  const now = document.activeElement;
  const shown = ALL.filter((side) => document.querySelector(SIDES[side]) !== null);
  return ALL.find((side) => now?.closest(SIDES[side])) ?? (shown.length === 1 ? (shown[0] ?? null) : null);
}

/** 窓の幅が、右の欄を 2 つ並べる境を越えたら伝える。画面の拡大 (⌘+) で CSS の幅が変わったときも、同じ。 */
export function useWide(notice: (event: SideNotice) => void): void {
  useEffect(() => {
    const query = matchMedia(WIDE_WINDOW);
    const tell = () => {
      notice({ kind: "wide", wide: query.matches, keep: kept() });
    };
    tell();
    query.addEventListener("change", tell);
    return () => {
      query.removeEventListener("change", tell);
    };
  }, [notice]);
}
