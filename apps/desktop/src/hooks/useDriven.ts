import { createContext, useContext } from "react";
import { markOf, type Drive } from "../logic/driven";
import { targetText } from "../logic/mapWords";
import type { ScreenTarget } from "../logic/mapTargets";
import { usePickable } from "./usePresses";

/** いま、エンベロープが動かしている先と、手で上書きした先の名前 (src/logic/driven.ts の `drives`)。つまみは、どの欄にあっても、これを見て印を付ける。 */
export const Driven = createContext<ReadonlyMap<string, Drive>>(new Map());

/** 部品 `map` の値を、いまエンベロープが動かしているか、手が上書きしているなら、その印: 部品の class と、ツールチップや読み上げに足す文。 */
export function useDriven(map: ScreenTarget | undefined) {
  const names = useContext(Driven);
  const name = map && targetText(map);
  return {
    ...markOf(name === undefined ? undefined : names.get(name)),
    /** LFO の先を選んでいるあいだ、選べる部品に付ける class。 */
    pickable: usePickable(name) ? " pickable" : "",
  };
}
