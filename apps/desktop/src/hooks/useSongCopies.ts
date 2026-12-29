import { useRef } from "react";
import type { Ends } from "../logic/action";
import { sameChosen, type Chosen } from "../logic/slots";
import { chose, startingAt, type Chose } from "../logic/songChoice";
import type { Spot } from "../logic/songLaid";
import type { Sight } from "../logic/window";
import { useLatest } from "./useLatest";

type Place = Omit<Spot, "clip">;

/** 答えを待っている写し: いちばん新しいものの置いたところと、選んでいるはずのもの。 */
interface Chain {
  at: readonly Place[];
  chosen: Chosen | null;
}

export interface SongCopies {
  /** 答えを待っている、いちばん新しい写しの、置いたところ。 */
  last: () => readonly Place[] | null;
  /** `at` に写した。届いたら、それを選んで、`show` に見せる。そのあいだに別のものを選んでいたら、そのまま。 */
  copied: (at: readonly Place[], show?: (place: Sight) => void) => Ends;
}

/** 写したら、新しいほうを選ぶ。答えの前にもう 1 度押せば、その写しの、すぐ後ろへ。 */
export function useSongCopies(selected: Chosen | null, choose: (next: Chose) => void): SongCopies {
  const latest = useLatest(selected);
  const copying = useRef<Chain | null>(null);
  return {
    last: () => copying.current?.at ?? null,
    copied: (at, show) => {
      const chain = copying.current ?? { at, chosen: selected };
      chain.at = at;
      copying.current = chain;
      const settle = () => {
        if (copying.current === chain && chain.at === at) copying.current = null;
      };
      return {
        passed: ({ project }) => {
          settle();
          const made = chose(startingAt(project, at), null);
          if (made.open === null || !sameChosen(latest.read(), chain.chosen)) return;
          chain.chosen = made.open;
          latest.mark(made.open);
          choose(made);
          show?.({ start: Math.min(...at.map(({ start }) => start)), end: Math.max(...at.map(({ end }) => end)) });
        },
        refused: settle,
      };
    },
  };
}
