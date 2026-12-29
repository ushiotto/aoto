import type { Action } from "../logic/action";
import type { Placed } from "../logic/slots";
import { chosenNow, liveSeveral, type Chose, type Several } from "../logic/songChoice";
import type { Project, View } from "../types";
import { useBound } from "./useBound";
import { useSongCopies, type SongCopies } from "./useSongCopies";
import type { SongHand } from "./useSongHand";
import type { Choosing } from "./useSongPick";

export type { Choosing } from "./useSongPick";

/** 曲の画面の、手とキーが受け取るもの。 */
export interface SongWork {
  view: View;
  choice: SongChoice;
  hand: SongHand;
  run: (action: Action) => void;
}

export interface SongChoice extends Choosing, SongCopies {
  /** 選んでいる配置すべて。1 つか、いくつもか、無ければ空。 */
  chosen: readonly Placed[];
  /** 2 つ以上を選んでいるか。 */
  many: boolean;
  /** いくつもの、その選択。選び直すまで、同じもの。 */
  several: Several | null;
  /** いくつも選ぶか、選び直す。 */
  choose: (next: Chose) => void;
}

/** 曲で選んでいる配置。1 つなら、下の欄に開くもの。いくつもなら、そのうちの 1 つが開いていて、それが選択から外れたら、1 つに戻る。 */
export function useSongChoice(project: Project, { selected, select }: Choosing): SongChoice {
  const [several, setSeveral] = useBound<Several>((held) => liveSeveral(held, project, selected));
  const choose = (next: Chose) => {
    setSeveral(next.several);
    select(next.open);
  };
  return {
    selected,
    select: (at) => {
      setSeveral(null);
      select(at);
    },
    chosen: chosenNow(project, selected, several),
    many: several !== null,
    several,
    choose,
    ...useSongCopies(selected, choose),
  };
}
