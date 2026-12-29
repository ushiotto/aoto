import type { Ends } from "../logic/action";
import type { Placed } from "../logic/slots";
import { sameChosen } from "../logic/slots";
import { chose, chosenNow, liveSeveral, startingAt, type Chose, type Several } from "../logic/songChoice";
import type { Spot } from "../logic/songLaid";
import type { Project } from "../types";
import { useBound } from "./useBound";
import { useLatest } from "./useLatest";
import type { Choosing } from "./useSongPick";

export interface SongChoice extends Choosing {
  /** 選んでいる配置すべて。1 つか、いくつもか、無ければ空。 */
  chosen: readonly Placed[];
  /** 2 つ以上を選んでいるか。 */
  many: boolean;
  /** いくつも選ぶか、選び直す。 */
  choose: (next: Chose) => void;
  /** 写したものが `spots` に届いたら、それを選ぶ。そのあいだに別のものを選んでいたら、そのまま。 */
  copied: (spots: readonly Spot[]) => Ends;
}

/** 曲で選んでいる配置。1 つなら、これまでどおり下の欄に開くもの。いくつもなら、そのうちの 1 つが開いていて、それが選択から外れたら、1 つに戻る。 */
export function useSongChoice(project: Project, { selected, select }: Choosing): SongChoice {
  const [several, setSeveral] = useBound<Several>((held) => liveSeveral(held, project, selected));
  const latest = useLatest(selected);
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
    choose,
    copied: (spots) => ({
      passed: (view) => {
        const made = startingAt(view.project, spots);
        if (made.length > 0 && sameChosen(latest.read(), selected)) choose(chose(made, null));
      },
    }),
  };
}
