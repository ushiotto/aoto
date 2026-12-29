// 動かしている配置の行き先に見せるもの。1 つでも、いくつもでも、同じ形。DOM に依存しない。
import type { GroupRow } from "./songGroup";
import type { Project, TrackId } from "../types";
import type { Landing, PlaceHold } from "./songMove";
import { landingWords } from "./songMoveWords";
import { SONG_ROW, songTracks } from "./songSight";
import type { Sight } from "./window";

/** 動かしている配置の行き先に、見せるもの。`start` と `end` と `row` は、言葉を添えるところ。 */
export interface Moving extends Sight {
  rows: readonly GroupRow[];
  /** 置けない理由。置けるなら null。 */
  refusal: string | null;
  words: string | null;
  /** 行き先の行 (0 始まり) と、それが見えているところの下の端か。 */
  row: number;
  low: boolean;
}

export type Scrolled = Pick<HTMLElement, "scrollTop" | "clientHeight">;
/** 行 `row` が、見えているところの下の端か。上の目盛りと、言葉を出すところの分も入れて。 */
export const isLow = (row: number, box: Scrolled | null): boolean =>
  box !== null && box.clientHeight > 0 && (row + 3) * SONG_ROW > box.scrollTop + box.clientHeight;

/** トラック `id` の行 (0 始まり)。 */
export const rowOf = (project: Project, id: TrackId): number =>
  songTracks(project).findIndex(({ track }) => track.id === id);

/** 1 つの配置の行き先の、見せ方。`more` は、言葉の終わりに足すもの。 */
export function movingOne(
  project: Project,
  hold: Pick<PlaceHold, "own" | "home">,
  landing: Landing,
  { low, more = null }: { low: boolean; more?: string | null },
): Moving {
  const { track, start, end, cuts, refusal } = landing;
  const words = [landingWords(hold, landing), more].filter((part) => part !== null);
  return {
    rows: [{ track, places: [{ start, end }], cuts }],
    refusal,
    words: words.length === 0 ? null : words.join("・"),
    row: rowOf(project, track.id),
    start,
    end,
    low,
  };
}
