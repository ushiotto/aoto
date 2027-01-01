import type { ComponentProps } from "react";
import type { TopHand } from "../hooks/useSongTop";
import { SongSignaturePanel } from "./SongSignaturePanel";
import { SongTempoPanel } from "./SongTempoPanel";

type Props = Omit<ComponentProps<typeof SongTempoPanel>, "hand"> & { top: TopHand };

/** 目盛りの上の旗を開いた欄。 */
export const SongFlagPanels = ({ top: { signature, tempo }, ...props }: Props) => (
  <>
    <SongSignaturePanel {...props} hand={signature} />
    <SongTempoPanel {...props} hand={tempo} />
  </>
);
