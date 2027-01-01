import type { ComponentProps, ReactNode } from "react";
import type { SongHand } from "../hooks/useSongHand";
import type { View } from "../types";
import { SongOverview } from "./SongOverview";
import { SongPlayhead } from "./SongPlayhead";

interface Props {
  view: View;
  hand: SongHand;
  /** 行をスクロールする要素に付けるもの。 */
  box: ComponentProps<"div">;
  /** 選んでいるものの言葉。`counts` なら、いくつ選んでいるかなので、目にも見せる。 */
  words: string | null;
  counts: boolean;
  children: ReactNode;
}

/** 曲の画面の骨組み: 全体の帯、縦にスクロールする行 (`children`)、その上に重ねる再生位置の線。 */
export function SongStage({ view, hand, box, words, counts, children }: Props) {
  return (
    <>
      <SongOverview view={view} hand={hand} />
      <div className="song-body">
        <div className="song-rows" {...box}>
          {children}
        </div>
        <div className="song-over">
          <SongPlayhead view={view} seen={hand.seen} width={hand.width} />
          <output className={counts ? "song-count" : "spoken"}>{words}</output>
        </div>
      </div>
      <output className="spoken">{hand.told}</output>
    </>
  );
}
