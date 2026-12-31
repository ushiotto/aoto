import type { ComponentProps } from "react";
import { ClipPlayhead } from "./ClipPlayhead";
import { OverdubbedNotes } from "./OverdubbedNotes";

export type RollLiveProps = ComponentProps<typeof ClipPlayhead> & ComponentProps<typeof OverdubbedNotes>;

/** ノートの上に重ねる、鳴っているあいだに動くもの: 重ねて弾いたノートと、再生位置の線。 */
export const RollLive = ({ view, track, clip, lowest, overdub }: RollLiveProps) => (
  <>
    <OverdubbedNotes view={view} clip={clip} lowest={lowest} overdub={overdub} />
    <ClipPlayhead view={view} track={track} clip={clip} />
  </>
);
