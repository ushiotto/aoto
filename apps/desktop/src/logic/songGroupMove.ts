// いくつもの配置 (か、1 つの写し) を、掴んで動かすこと。行き先は、掴んだものを線に合わせて決め、ほかは同じだけずれる。DOM に依存しない。
import type { PlacementSummary, Project } from "../types";
import type { ScreenCommand } from "./action";
import { DRAG_THRESHOLD } from "./clipMoves";
import { namedAs } from "./songChoice";
import {
  groupCommand,
  groupLanding,
  groupLoss,
  groupWords,
  heldBack,
  membersOf,
  type GroupLanding,
  type Member,
} from "./songGroup";
import type { Spot } from "./songLaid";
import { spanTo, type PlaceHold } from "./songMove";
import type { Moving } from "./songMoving";
import type { Scale } from "./songRuler";
import { songTracks } from "./songSight";

/** いま離したら決まること。 */
export interface GroupAim {
  members: readonly Member[];
  landing: GroupLanding;
  copies: boolean;
}

/** 掴んだもの。いくつもを、いっぺんに引ける。 */
export interface SongHeld extends PlaceHold {
  /** 一緒に動くもの。選んだいくつもの中の 1 つを掴めば、その全部。端か、選んでいないものを掴めば、空。 */
  with: readonly Member[];
  /** ⇧ か ⌘ を押して掴んだ: 動かさずに離せば、選んだものに足す・外す。 */
  adds: boolean;
}

const copiesIn = ({ to, edge }: PlaceHold) => edge === null && to?.copies === true;
/** いくつもの道を通るか。1 つを動かすだけ・端を引くだけなら false。 */
export const isGroup = (hold: SongHeld): boolean => hold.with.length > 1 || copiesIn(hold);

const isStill = ({ beats, rows }: GroupLanding["by"]) => beats === 0 && rows === 0;

/** `by` だけ動かす・写すと決まること。どこへも動かないなら null。 */
export function aimBy(
  project: Project,
  members: readonly Member[],
  by: GroupLanding["by"],
  copies: boolean,
): GroupAim | null {
  const held = heldBack(project, members, by);
  if (members.length === 0 || isStill(held)) return null;
  return { members, landing: groupLanding(project, members, held, copies), copies };
}

/** いま離したら決まること。`project` は、描いている曲。動かしていないか、もとのところなら null。 */
export function groupAim(hold: SongHeld, project: Project, scale: Scale): GroupAim | null {
  const { own, home, to } = hold;
  if (to === null) return null;
  const rows = songTracks(project).map(({ track }) => track.id);
  const members = hold.with.length > 1 ? hold.with : membersOf(project, [{ track: home, clip: own.clip.id }]);
  const start = Math.abs(to.x - hold.at.x) >= DRAG_THRESHOLD ? spanTo(hold, to, scale).start : own.start;
  const by = { beats: start - own.start, rows: rows.indexOf(to.track) - rows.indexOf(home) };
  return aimBy(project, members, by, copiesIn(hold));
}

export const sameAim = (a: GroupAim | null, b: GroupAim | null): boolean =>
  a !== null &&
  b !== null &&
  a.copies === b.copies &&
  a.landing.by.beats === b.landing.by.beats &&
  a.landing.by.rows === b.landing.by.rows;

export const losesNothingAt = (project: Project, { members, landing }: GroupAim): boolean =>
  groupLoss(project, members, landing) === null;

/** 行き先に見せるもの。言葉は、`beside` (掴んでいるか、開いている配置) の行き先に添える。 */
export function groupMoving(
  project: Project,
  { members, landing, copies }: GroupAim,
  beside: PlacementSummary,
  { low, more }: { low: boolean; more?: string },
): Moving {
  const { beats, rows } = landing.by;
  const words = groupWords(project, members, landing, copies);
  const row = members.find(({ own }) => own.clip.id === beside.clip.id)?.row ?? members[0]?.row ?? 0;
  return {
    rows: landing.rows,
    refusal: null,
    words: more === undefined ? words : `${words}・${more}`,
    row: row + rows,
    start: beside.start + beats,
    end: beside.end + beats,
    low,
  };
}

export const groupSent = (project: Project, { members, landing, copies }: GroupAim): ScreenCommand =>
  groupCommand(
    namedAs(
      project,
      members.map(({ own }) => ({ clip: own.clip.id })),
    ),
    landing.by,
    copies,
  );

/** どれが、どこへ行くか。写したものなら、もとのクリップの番号で言う。 */
export function spotsOf(project: Project, { members, landing: { by } }: GroupAim): Spot[] {
  const rows = songTracks(project).map(({ track }) => track.id);
  return members.flatMap(({ own, row }) => {
    const track = rows[row + by.rows];
    const [start, end] = [own.start + by.beats, own.end + by.beats];
    return track === undefined ? [] : [{ track, clip: own.clip.id, start, end }];
  });
}
