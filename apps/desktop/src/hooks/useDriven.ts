import { createContext, useContext } from "react";
import { markOf } from "../logic/driven";
import { targetText } from "../logic/mapWords";
import type { ScreenTarget } from "../logic/mapTargets";

/** いま、エンベロープが動かしている先の名前 (src/logic/driven.ts の `drivenNames`)。つまみは、どの欄にあっても、これを見て印を付ける。 */
export const Driven = createContext<ReadonlySet<string>>(new Set());

/** 部品 `map` の値を、いまエンベロープが動かしているなら、その印: 部品の class と、ツールチップや読み上げに足す文。 */
export function useDriven(map: ScreenTarget | undefined) {
  const names = useContext(Driven);
  return markOf(map !== undefined && names.has(targetText(map)));
}
