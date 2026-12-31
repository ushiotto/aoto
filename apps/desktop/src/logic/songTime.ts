// ループの範囲で、曲の時間を入れる・抜く。すべてのトラックが、いっぺんに動く。何かを失うなら、1 回めは見せるだけ。
// 決まりはアプリのもの (`aoto-core` の `time_edit.rs`)。DOM に依存しない。
import type { DocumentId, Project, View } from "../types";
import type { Explained, ScreenCommand } from "./action";
import { cutBy, cutText } from "./songCut";
import type { GroupRow } from "./songGroup";
import { AGAIN } from "./songKeyEdit";
import { isLow, type Moving, type Scrolled } from "./songMoving";
import { sameRange, type LoopSpan } from "./songRuler";
import { songTracks } from "./songSight";
import { changesOf, sameChanges } from "./songSignature";
import { sameLines, sameSongs } from "./songSpans";

/** 見せて、もう 1 度押すのを待っている、抜く範囲。 */
export interface TimeAsked {
  range: LoopSpan;
  document: DocumentId;
  /** 見せたときの中身。 */
  project: Project;
  /** 言葉を添える行 (0 始まり) と、それが見えているところの下の端か。 */
  row: number;
  low: boolean;
}

const NOTHING: Explained = {
  explained: () => null,
  refusal: () => "ループの範囲とその後ろには、曲に動かすものがありません",
};

const rangeOf = ({ transport: { loop } }: Project): LoopSpan => ({ start: loop.start, end: loop.end });
const hasLines = ({ tracks, master }: Project): boolean =>
  [...tracks, master].some((own) => (own.lines ?? []).length > 0);
/** 範囲の頭から後ろに、動くか消えるものがあるか。線の点の場所は届いていないので、線があれば、あることにする。 */
const reaches = (project: Project, start: number): boolean =>
  hasLines(project) ||
  changesOf(project).some(({ at }) => at >= start) ||
  project.tracks.some(({ song }) => (song?.placements ?? []).some(({ end }) => end > start));

/** ループの範囲と同じ長さの時間を、その頭に入れる。 */
export function insertTime(project: Project): ScreenCommand | Explained {
  const { start, end } = rangeOf(project);
  return reaches(project, start) ? { type: "arrange_insert_time", at: start, length: end - start } : NOTHING;
}

/** ループの範囲を、曲から抜く。 */
export function deleteTime(project: Project): ScreenCommand | Explained {
  const { start, end } = rangeOf(project);
  return reaches(project, start) ? { type: "arrange_delete_time", start, end } : NOTHING;
}

/** 範囲と一緒に、切られるか消える配置。行ごと。 */
const cutRows = (project: Project, range: LoopSpan): GroupRow[] =>
  songTracks(project).map(({ track }) => ({
    track,
    places: [],
    cuts: cutBy(track.song?.placements ?? [], null, range),
  }));

/** 範囲と一緒に消える、拍子の変化の数。終わりにあるものは、詰めた先に残る。 */
const lostChanges = (project: Project, { start, end }: LoopSpan): number =>
  changesOf(project).filter(({ at }) => at >= start && at < end).length;

/** 範囲を抜くと失うものがあれば、見せて待つもの。無ければ null。`box` は、行の並ぶところのスクロール。 */
export function askTime({ project, document }: View, box: Scrolled | null): TimeAsked | null {
  const range = rangeOf(project);
  if (!reaches(project, range.start)) return null;
  const first = cutRows(project, range).findIndex(({ cuts }) => cuts.length > 0);
  if (first === -1 && !hasLines(project) && lostChanges(project, range) === 0) return null;
  const row = Math.max(first, 0);
  return { range, document, project, row, low: isLow(row, box) };
}

/** 見せたままか。範囲か、曲か、線が変わったら null。 */
export const liveTime = (asked: TimeAsked, { document, project }: Pick<View, "document" | "project">) =>
  asked.document === document &&
  sameRange(asked.range, rangeOf(project)) &&
  sameSongs(asked.project, project) &&
  sameLines(asked.project, project) &&
  sameChanges(changesOf(asked.project), changesOf(project))
    ? asked
    : null;

/** 待っているあいだに見せるもの: 失うところの斜線と、数。 */
export function shownTime(project: Project, { range, row, low }: TimeAsked): Moving {
  const rows = cutRows(project, range);
  const lost = lostChanges(project, range);
  const words = [
    cutText(rows.flatMap(({ cuts }) => cuts)),
    lost > 0 ? `拍子の変化 ${lost} 個を消す` : null,
    hasLines(project) ? "ここにある線の点も消す" : null,
    AGAIN,
  ];
  return {
    rows,
    refusal: null,
    words: ["範囲を抜く", ...words.filter((part) => part !== null)].join("・"),
    row,
    low,
    ...range,
  };
}
