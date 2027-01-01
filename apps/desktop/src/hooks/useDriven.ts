import { createContext, useContext } from "react";
import { markOf, type Drive } from "../logic/driven";
import { targetText } from "../logic/mapWords";
import type { ScreenTarget } from "../logic/mapTargets";
import { swingText, type Swing } from "../logic/swing";
import type { View } from "../types";
import { usePickable } from "./usePresses";

/** いま、エンベロープが動かしている先と、手で上書きした先の名前 (src/logic/driven.ts の `drives`)。つまみは、どの欄にあっても、これを見て印を付ける。 */
export const Driven = createContext<ReadonlyMap<string, Drive>>(new Map());

/** LFO が揺らしている先 (src/logic/swing.ts の `swingsOf`) と、その位置を求めるのに要る、いまの表示。 */
export const Swung = createContext<{ view: View | null; swings: ReadonlyMap<string, Swing> }>({
  view: null,
  swings: new Map(),
});

/** 先の自分の線に負けている線を持つマクロと、そのことの文 (src/logic/driven.ts の `beatens`)。 */
export const Beaten = createContext<ReadonlyMap<string, string>>(new Map());

/** マクロが回しているつまみと、そのマクロの名前 (src/logic/macroMarks.ts)。 */
export const Turned = createContext<ReadonlyMap<string, string>>(new Map());

/** 部品 `map` の値を、いまエンベロープが動かしているか、手が上書きしているか、LFO が揺らしているなら、その印: 部品の class と、ツールチップや読み上げに足す文。 */
export function useDriven(map: ScreenTarget | undefined) {
  const names = useContext(Driven);
  const { swings } = useContext(Swung);
  const turned = useContext(Turned);
  const name = map && targetText(map);
  const swing = name === undefined ? undefined : swings.get(name);
  const macro = name === undefined ? undefined : turned.get(name);
  const beaten = useContext(Beaten);
  const mark = markOf(
    name === undefined ? undefined : names.get(name),
    swing && swingText(swing),
    name === undefined ? undefined : beaten.get(name),
  );
  return {
    ...mark,
    say: (text: string) => mark.say(macro === undefined ? text : `${text}。マクロ ${macro} が回す`),
    /** 回しているマクロの名前。なければ undefined。 */
    macro,
    /** LFO が揺らしていれば、そのこと (つまみの上に、帯を描く)。 */
    swing,
    /** LFO の先を選んでいるあいだ、選べる部品に付ける class。 */
    pickable: usePickable(name) ? " pickable" : "",
  };
}
