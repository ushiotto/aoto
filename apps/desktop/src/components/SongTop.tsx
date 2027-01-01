import type { ComponentProps } from "react";
import type { TopHand } from "../hooks/useSongTop";
import { SongRuler } from "./SongRuler";
import { SongZoom } from "./SongZoom";

type Props = ComponentProps<typeof SongZoom> & { top: TopHand };

/** 曲の画面の上の行: 道具のボタンと、目盛り。 */
export function SongTop(props: Props) {
  const { top, hand, view } = props;
  return (
    <div className="song-top">
      <SongZoom {...props} />
      <SongRuler lane={hand.lane} top={top} seen={hand.seen} width={hand.width} project={view.project} />
    </div>
  );
}
