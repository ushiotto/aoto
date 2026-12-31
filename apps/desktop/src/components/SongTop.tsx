import type { ComponentProps } from "react";
import type { TopHand } from "../hooks/useSongTop";
import { SongRuler } from "./SongRuler";
import { SongZoom } from "./SongZoom";

type Props = Omit<ComponentProps<typeof SongZoom>, "addSignature"> & { top: TopHand };

/** 曲の画面の上の行: 道具のボタンと、目盛り。 */
export function SongTop({ top: { ruler, signature }, ...zoom }: Props) {
  const { hand, view } = zoom;
  return (
    <div className="song-top">
      <SongZoom {...zoom} addSignature={signature.add} />
      <SongRuler
        lane={hand.lane}
        hand={ruler}
        seen={hand.seen}
        width={hand.width}
        project={view.project}
        signature={signature}
      />
    </div>
  );
}
