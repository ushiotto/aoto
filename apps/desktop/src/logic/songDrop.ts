// 曲の配置のドラッグの、掴む・見せる・離す。1 つでも、いくつもでも。DOM に依存しない。
import type { Project, Track } from "../types";
import type { ScreenCommand } from "./action";
import type { Placed } from "./slots";
import { membersOf } from "./songGroup";
import {
  groupAim,
  groupMoving,
  groupSent,
  isGroup,
  losesNothingAt,
  sameAim,
  spotsOf,
  type GroupAim,
  type SongHeld,
} from "./songGroupMove";
import { gripPlace, landingOf, livePlace, movePlacement, sameLanding, type Landing } from "./songMove";
import { movingOne, type Moving } from "./songMoving";
import { losesNothing } from "./songMoveWords";
import type { Scale } from "./songRuler";
import { sameSongs } from "./songSpans";

export type { SongHeld } from "./songGroupMove";

/** `home` の行の `point` を押した。`project` は、描いている曲。そこに配置が無ければ null。 */
export function gripSong(
  project: Project,
  home: Track,
  point: { x: number; y: number },
  scale: Scale,
  { chosen, adds }: { chosen: readonly Placed[]; adds: boolean },
): SongHeld | null {
  const hold = gripPlace(project.tracks, home, point, scale);
  if (hold === null) return null;
  const isChosen = hold.edge === null && chosen.some(({ clip }) => clip === hold.own.clip.id);
  return { ...hold, with: isChosen ? membersOf(project, chosen) : [], adds };
}

/** 掴んだときのままか。いくつもなら、どれかの曲がほかから変わっても、違う: 見せていたものと、違うものを切る。 */
export function isLive(hold: SongHeld, tracks: readonly Track[]): boolean {
  if (!isGroup(hold)) return livePlace(hold, tracks) !== null;
  return hold.tracks === tracks || sameSongs({ tracks: [...hold.tracks] }, { tracks: [...tracks] });
}

/** いま離したら決まること。1 つを動かすか端を引くなら `one`、いくつもか写しなら `all`。 */
export interface Landed {
  one: Landing | null;
  all: GroupAim | null;
}
export function landedAt(project: Project, hold: SongHeld, scale: Scale): Landed {
  return isGroup(hold)
    ? { one: null, all: groupAim(hold, project, scale) }
    : { one: landingOf(hold, project.tracks, scale), all: null };
}

/** もとのところを薄く描くクリップ。写すなら、もとも残るので、無い。 */
export const liftedIn = ({ own, with: together, to }: SongHeld): number[] =>
  to === null || to.copies === true ? [] : [own.clip.id, ...together.map((member) => member.own.clip.id)];

/** 引いているものの行き先に見せるもの。 */
export function shownAt(project: Project, hold: SongHeld, { one, all }: Landed): Moving | null {
  const low = hold.to?.low === true;
  if (all !== null) return groupMoving(project, all, hold.own, { low });
  return one && movingOne(project, hold, one, { low });
}

/** 離して送るもの。`shown` は、見せていた行き先: すばやく離すと、まだ描いていないところへ置く。何かを失うなら、見せていないので、置かない。 */
export function droppedAt(
  project: Project,
  hold: SongHeld,
  { one, all }: Landed,
  shown: Landed | null,
): { to: ReturnType<typeof spotsOf>; alone: ScreenCommand; copies: boolean } | null {
  if (all !== null) {
    if (!sameAim(all, shown?.all ?? null) && !losesNothingAt(project, all)) return null;
    return { to: spotsOf(project, all), alone: groupSent(project, all), copies: all.copies };
  }
  if (one?.refusal !== null) return null;
  if (!sameLanding(one, shown?.one ?? null) && !losesNothing(hold, one)) return null;
  const { track, start, end } = one;
  const to = [{ track: track.id, clip: hold.own.clip.id, start, end }];
  return { to, alone: movePlacement(hold, one), copies: false };
}
