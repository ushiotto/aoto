import { createContext, useContext } from "react";
import { hitsOf, type Hits } from "../logic/warpJoin";
import type { SampleOutline } from "../types";

/** 開いている出力のレート (Hz)。開いていなければ null。伸び縮みさせるループの重ね方が、これで変わる。 */
export const OutputRate = createContext<number | null>(null);

/** 音の絵 `outline` を、いま開いている出力で鳴らすときの、つなぎ方を決めるもの。 */
export const useHits = (outline: SampleOutline | null): Hits => hitsOf(outline, useContext(OutputRate));
