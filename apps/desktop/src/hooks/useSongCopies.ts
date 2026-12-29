import { useRef } from "react";
import type { Ends } from "../logic/action";
import { sameChosen, type Chosen } from "../logic/slots";
import type { TrackId } from "../types";
import { useLatest } from "./useLatest";
import type { Choosing } from "./useSongPick";

/** 答えを待っている複製: いちばん新しいものの置いたところと、選んでいるはずのもの。 */
interface Chain {
  at: { track: TrackId; start: number };
  length: number;
  chosen: Chosen | null;
}

/** 複製したら、新しいほうを選ぶ。答えの前にもう 1 度押せば、その複製の、すぐ後ろへ。 */
export function useSongCopies({ selected, select }: Choosing, show: (place: { start: number; end: number }) => void) {
  const latest = useLatest(selected);
  const copying = useRef<Chain | null>(null);
  return {
    /** 答えを待っている、いちばん新しい複製。 */
    last: () => copying.current,
    copied: (track: TrackId, start: number, length: number): Ends => {
      const at = { track, start };
      const chain = copying.current ?? { at, length, chosen: selected };
      chain.at = at;
      copying.current = chain;
      const settle = () => {
        if (copying.current === chain && chain.at === at) copying.current = null;
      };
      return {
        passed: ({ project }) => {
          settle();
          const song = project.tracks.find(({ id }) => id === track)?.song?.placements ?? [];
          const made = song.find((one) => one.start === start);
          // そのあいだに別のものを選んでいたら、そのまま。
          if (made === undefined || !sameChosen(latest.read(), chain.chosen)) return;
          chain.chosen = { track, clip: made.clip.id };
          latest.mark(chain.chosen);
          select(chain.chosen);
          show(made);
        },
        refused: settle,
      };
    },
  };
}
