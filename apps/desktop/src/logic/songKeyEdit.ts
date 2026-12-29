// 選んだ曲の配置を、キーで直すこと: 複製する、動かす、端を引く、分ける。何かを失うなら、1 回めは見せるだけで、もう 1 度押すと送る。DOM に依存しない。
import { MIN_PLACEMENT } from "../parameters";
import type { ClipId, DocumentId, Project, Track, TrackId, View } from "../types";
import type { Explained, Intent, ScreenCommand } from "./action";
import { cutBy } from "./songCut";
import { placeOf, sourceIn, type KeyEdit, type Source } from "./songKeyPlace";
import { movePlacement, sameLanding, type Landing, type PlaceHold } from "./songMove";
import { isLow, movingOne, rowOf, type Moving, type Scrolled } from "./songMoving";
import { losesNothing } from "./songMoveWords";
import type { Scale } from "./songRuler";
import { sameSpans } from "./songSpans";

export type { KeyEdit } from "./songKeyPlace";

/** キー 1 回で決まること。 */
export interface KeyAim {
  edit: KeyEdit;
  hold: Pick<PlaceHold, "own" | "home" | "edge">;
  landing: Landing;
  /** 何も失わないか。 */
  harmless: boolean;
}

/** `source` を `edit` で直すと決まること。もう無いか、することが無ければ null。 */
export function aimOf(project: Project, source: Source, edit: KeyEdit, scale: Scale): KeyAim | null {
  const found = sourceIn(project, source);
  const place = found && placeOf(project, found, edit, scale);
  if (!found || !place) return null;
  const { own, track: home } = found;
  const { track, edge, start, end } = place;
  if (track.id === home.id && start === own.start && end === own.end) return null;
  const held = track.id === home.id ? own.clip.id : null;
  const cuts = cutBy(track.song?.placements ?? [], held, { start, end });
  const hold = { own, home: home.id, edge };
  const landing = { track, start, end, cuts, refusal: null };
  return { edit, hold, landing, harmless: losesNothing(hold, landing) };
}

/** 決まったことを、いま送る Command。 */
export const aimed = ({ edit, hold, landing }: KeyAim): ScreenCommand =>
  edit === "duplicate"
    ? { type: "arrange_duplicate", track: { id: hold.home }, placement: { clip: hold.own.clip.id }, at: null }
    : movePlacement(hold, landing);

/** 何も失わないときだけする。続けて押しても、前の答えのあとの曲から、1 つずつ進む。そのあいだに失うものができていれば、何もしない (もう 1 度押せば、見える)。 */
export const harmlessly =
  (source: Source, edit: KeyEdit, scale: Scale): Intent =>
  (project) => {
    const aim = aimOf(project, source, edit, scale);
    return aim?.harmless === true ? aimed(aim) : null;
  };

/** 見せて、もう 1 度押すのを待っているもの。 */
export interface Asked extends KeyAim {
  document: DocumentId;
  /** 見せたときの、トラックの並び。 */
  tracks: readonly Track[];
  /** 行き先の行が、見えているところの下の端か: 言葉は、行の上に出す。 */
  low: boolean;
}

const byId = (list: readonly Track[], id: TrackId) => list.find((track) => track.id === id);
/** 見せたままか。もとか行き先のトラックの曲が変わったら null。 */
export function liveAsked(asked: Asked, document: DocumentId, tracks: readonly Track[], chosen: ClipId | null) {
  const same = (id: TrackId) => byId(tracks, id) !== undefined && sameSpans(byId(asked.tracks, id), byId(tracks, id));
  const { hold, landing } = asked;
  const isSame =
    asked.document === document && chosen === hold.own.clip.id && same(hold.home) && same(landing.track.id);
  return isSame ? asked : null;
}

/** `aim` を見せて待つ。`box` は、行の並ぶところのスクロール。 */
export function askAgain({ project, document }: View, aim: KeyAim, box: Scrolled | null): Asked {
  return { ...aim, document, tracks: project.tracks, low: isLow(rowOf(project, aim.landing.track.id), box) };
}

/** 見せて待っているときの、言葉の終わり。 */
export const AGAIN = "もう 1 度押すと決まる";

/** 待っているあいだ、行き先に見せるもの。引いているときと同じ斜線と、言葉。 */
export const shownAsked = (project: Project, { hold, landing, low }: Asked): Moving =>
  movingOne(project, hold, landing, { low, more: AGAIN });

/** 2 回めに押したことになるか: 見せたのと、同じキーで、同じ行き先。 */
export const isSecond = (asked: Asked | null, aim: KeyAim): boolean =>
  asked !== null && asked.edit === aim.edit && sameLanding(asked.landing, aim.landing);

/** 選んだ配置を、拍 `beat` で分ける。中に無ければ、わけを言う。 */
export function splitAt(clip: ClipId, beat: number): Explained {
  const inside = (project: Project) => {
    const found = sourceIn(project, { clip });
    if (found === null) return null;
    const { start, end } = found.own;
    return { ...found, isIn: beat - start >= MIN_PLACEMENT && end - beat >= MIN_PLACEMENT };
  };
  return {
    explained: (project) => {
      const found = inside(project);
      if (found?.isIn !== true) return null;
      return { type: "arrange_split", track: { id: found.track.id }, placement: { clip }, at: beat };
    },
    refusal: (project) =>
      inside(project)?.isIn === false ? "再生位置が、選んだ配置の中にありません (ここで分けます)" : null,
  };
}
