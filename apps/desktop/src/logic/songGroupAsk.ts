// 選んだいくつもの配置を直すキーを、もう 1 度押すのを待つこと。DOM に依存しない。
import type { ClipId, DocumentId, PlacementSummary, Project, Track, View } from "../types";
import type { Placed } from "./slots";
import type { GroupEdit } from "./songGroupEdit";
import { groupMoving, sameAim, type GroupAim } from "./songGroupMove";
import { AGAIN } from "./songKeyEdit";
import { isLow, type Moving, type Scrolled } from "./songMoving";
import { sameSongs } from "./songSpans";

/** 見せて、もう 1 度押すのを待っているもの。 */
export interface GroupAsked {
  edit: GroupEdit;
  aim: GroupAim;
  /** 言葉を添える、開いている配置。 */
  beside: PlacementSummary;
  document: DocumentId;
  tracks: readonly Track[];
  low: boolean;
}

export function askGroup(
  { project, document }: View,
  edit: GroupEdit,
  aim: GroupAim,
  beside: PlacementSummary,
  box: Scrolled | null,
): GroupAsked {
  const { row } = groupMoving(project, aim, beside, { low: false });
  return { edit, aim, beside, document, tracks: project.tracks, low: isLow(row, box) };
}

/** 見せたままか。どれかの曲か、選んだものが変わったら null。 */
export function liveGroupAsked(
  asked: GroupAsked,
  { document, project: { tracks } }: Pick<View, "document" | "project">,
  chosen: readonly Placed[],
): GroupAsked | null {
  const { members } = asked.aim;
  const clips = new Set<ClipId>(members.map(({ own }) => own.clip.id));
  const isSame =
    asked.document === document &&
    chosen.length === members.length &&
    chosen.every(({ clip }) => clips.has(clip)) &&
    sameSongs({ tracks: [...asked.tracks] }, { tracks: [...tracks] });
  return isSame ? asked : null;
}

/** 待っているあいだ、行き先に見せるもの。 */
export const shownGroup = (project: Project, { aim, beside, low }: GroupAsked): Moving =>
  groupMoving(project, aim, beside, { low, more: AGAIN });

/** 2 回めに押したことになるか。 */
export const isSecondGroup = (asked: GroupAsked | null, edit: GroupEdit, aim: GroupAim): boolean =>
  asked?.edit === edit && sameAim(asked.aim, aim);
