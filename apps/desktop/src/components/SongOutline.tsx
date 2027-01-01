import { memo } from "react";
import { allDrawAlike } from "../logic/songBlocks";
import { outlineOf } from "../logic/songOverview";
import type { PlacementSummary } from "../types";

interface Props {
  /** トラックごとの配置。まだ届いていなければ null。 */
  songs: readonly (readonly PlacementSummary[] | null)[];
  /** 曲の長さ (拍)。 */
  whole: number;
  width: number;
}

/** 曲の全体の帯の、すべてのトラックの配置。線画 1 本。配置か、長さか、幅が変わったときだけ描き直す。 */
export const SongOutline = memo(
  function SongOutline({ songs, whole, width }: Props) {
    return <path className="overview-blocks" d={outlineOf(songs, whole, width)} transform="translate(0 3)" />;
  },
  (before, after) =>
    before.whole === after.whole && before.width === after.width && allDrawAlike(before.songs, after.songs),
);
