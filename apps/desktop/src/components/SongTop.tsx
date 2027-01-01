import type { ComponentProps } from "react";
import { useKeyNames } from "../hooks/useKeys";
import type { TopHand } from "../hooks/useSongTop";
import { SongRuler } from "./SongRuler";
import { SongZoom } from "./SongZoom";

type Props = Omit<ComponentProps<typeof SongZoom>, "addSignature"> & {
  top: TopHand;
  /** 曲に、まだ何も置いていない。 */
  isEmpty: boolean;
};

/** 1 つの文字列で書く: JSX の行の折り返しは、空白になって見える。 */
const emptyText = (remove: string): string =>
  "曲はまだ空です。Session の画面で、シーンの横か、開いたクリップの上の「+曲」を押すと、ここに並びます。" +
  `置いたものは、ドラッグで動かせます (端なら、縮める・延ばす。${remove} で消す)。`;

/** 曲の画面の上の行: 道具のボタンと、目盛り。曲が空なら、その下に、はじめ方。 */
export function SongTop({ top: { ruler, signature }, isEmpty, ...zoom }: Props) {
  const { shortcutOf } = useKeyNames();
  const { hand, view } = zoom;
  return (
    <>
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
      {isEmpty && <p className="song-empty">{emptyText(shortcutOf("placement_remove"))}</p>}
    </>
  );
}
