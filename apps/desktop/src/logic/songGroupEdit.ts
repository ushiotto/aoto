// 選んだいくつもの配置を、キーで直すこと: まとめて動かす、すぐ後ろへ写す、消す。何かを失うなら、1 回めは見せるだけ。DOM に依存しない。
import type { Project, TrackId } from "../types";
import type { Explained, Intent, ScreenCommand } from "./action";
import type { Placed } from "./slots";
import { namedAs, startingAt } from "./songChoice";
import { groupSpan, membersOf, type Member } from "./songGroup";
import { aimBy, groupSent, losesNothingAt, type GroupAim } from "./songGroupMove";
import type { KeyEdit } from "./songKeyPlace";
import { lineBeside, type Scale } from "./songRuler";
import { songTracks } from "./songSight";

/** いくつもに、いっぺんに効くもの。端を引くのは、1 つにだけ。 */
export type GroupEdit = Extract<KeyEdit, "duplicate" | `move_${string}`>;
export const isGroupEdit = (edit: KeyEdit): edit is GroupEdit => edit === "duplicate" || edit.startsWith("move_");

/** 1 つにだけ効くキーを、いくつも選んで押したとき: 送らずに、わけを言う。 */
export const ONE_ONLY: Explained = {
  explained: () => null,
  refusal: () => "端を引く・分けるのは、1 つずつです。配置を 1 つだけ選んでください",
};

/** 直すもの: 選んだ配置か、まだ ID の分からない写しなら、置いたところ。 */
export type GroupSource = { chosen: readonly Placed[] } | { places: readonly { track: TrackId; start: number }[] };

/** いまの曲での、直すもの。1 つでも無くなっていれば、空。 */
export function sourcesIn(project: Project, source: GroupSource): Member[] {
  if ("chosen" in source) {
    const members = membersOf(project, source.chosen);
    return members.length === source.chosen.length ? members : [];
  }
  const found = startingAt(project, source.places);
  return found.length === source.places.length ? membersOf(project, found) : [];
}

/** 上か下の、全部を置ける、いちばん近い行の並びへ。無ければ null。 */
function besideRows(project: Project, members: readonly Member[], direction: 1 | -1): GroupAim | null {
  for (let rows = 1; rows < songTracks(project).length; rows += 1) {
    const aim = aimBy(project, members, { beats: 0, rows: rows * direction }, false);
    if (aim?.landing.by.rows === rows * direction) return aim;
  }
  return null;
}

/** `edit` で決まること。端にいて、することが無ければ null。写しは、全部の頭からいちばんうしろの終わりまでぶん、後ろへ。 */
export function keyAim(project: Project, members: readonly Member[], edit: GroupEdit, scale: Scale): GroupAim | null {
  if (members.length === 0) return null;
  const { start, end } = groupSpan(members);
  switch (edit) {
    case "duplicate":
      return aimBy(project, members, { beats: end - start, rows: 0 }, true);
    case "move_back":
    case "move_next": {
      const line = lineBeside({ beats: start, rolling: false }, edit === "move_next" ? 1 : -1, scale, Infinity);
      return aimBy(project, members, { beats: (line ?? start) - start, rows: 0 }, false);
    }
    case "move_up":
    case "move_down":
      return besideRows(project, members, edit === "move_down" ? 1 : -1);
    default:
      return edit satisfies never;
  }
}

/** 何も失わないときだけする。続けて押しても、前の答えのあとの曲から、1 つずつ進む。 */
export const groupHarmlessly =
  (source: GroupSource, edit: GroupEdit, scale: Scale): Intent =>
  (project) => {
    const aim = keyAim(project, sourcesIn(project, source), edit, scale);
    return aim === null || !losesNothingAt(project, aim) ? null : groupSent(project, aim);
  };

/** 選んだものすべてを、曲から消す。 */
export const removeAll = (project: Project, chosen: readonly Placed[]): ScreenCommand => ({
  type: "placements_remove",
  placements: namedAs(project, chosen),
});
