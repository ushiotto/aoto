// いくつもの配置を、いっぺんに動かす・写すときの行き先と、そこで切られるもの。どれも同じだけずれるので、間隔は変わらない。DOM に依存しない。
import type { ClipId, PlacementSummary, PlacementsRef, Project, Track } from "../types";
import type { ScreenCommand } from "./action";
import { contentOf } from "./clips";
import { wrongTrack } from "./clipMoves";
import { storedIn } from "./lane";
import type { Placed } from "./slots";
import { cutsBy, cutText, type Cut } from "./songCut";
import { songTracks } from "./songSight";
import type { Sight } from "./window";

/** 選んだ配置 1 つと、その行 (クリップを置けるトラックだけを数えて、0 始まり)。 */
export interface Member {
  own: PlacementSummary;
  row: number;
}

/** どれだけずらすか。 */
export interface By {
  beats: number;
  rows: number;
}

/** 行き先 1 行ぶん: 置くところと、そこで切られるもの。 */
export interface GroupRow {
  track: Track;
  places: Sight[];
  cuts: Cut[];
}

export interface GroupLanding {
  by: By;
  rows: GroupRow[];
}

/** 選んだもの。行の順、始まりの順。 */
export function membersOf(project: Project, chosen: readonly Placed[]): Member[] {
  const clips = new Set(chosen.map(({ clip }) => clip));
  return songTracks(project).flatMap(({ track }, row) =>
    (track.song?.placements ?? []).filter(({ clip }) => clips.has(clip.id)).map((own) => ({ own, row })),
  );
}

/** 全部の頭から、いちばんうしろの終わりまで (拍)。 */
export const groupSpan = (members: readonly Member[]): Sight => ({
  start: members.reduce((least, { own }) => Math.min(least, own.start), Infinity),
  end: members.reduce((most, { own }) => Math.max(most, own.end), 0),
});

/** 全部が置けるところまでで止める: 曲の頭より前へは行かず、行は、どれも置ける、いちばん遠いところまで。 */
export function heldBack(project: Project, members: readonly Member[], { beats, rows }: By): By {
  const tracks = songTracks(project).map(({ track }) => track);
  const fits = (by: number) =>
    members.every(({ own, row }) => {
      const to = tracks[row + by];
      return to !== undefined && wrongTrack(own.clip, to) === null;
    });
  let by = Math.trunc(rows);
  while (by !== 0 && !fits(by)) by -= Math.sign(by);
  return { beats: Math.max(beats, -groupSpan(members).start), rows: by };
}

/** `by` だけずらした行き先。`copies` なら、もとも残るので、もとも切られる。 */
export function groupLanding(project: Project, members: readonly Member[], by: By, copies: boolean): GroupLanding {
  const held: ReadonlySet<ClipId> = new Set(copies ? [] : members.map(({ own }) => own.clip.id));
  const places = new Map<number, Sight[]>();
  for (const { own, row } of members) {
    const place = { start: own.start + by.beats, end: own.end + by.beats };
    const on = places.get(row + by.rows);
    if (on === undefined) places.set(row + by.rows, [place]);
    else on.push(place);
  }
  const rows = songTracks(project).flatMap(({ track }, row) => {
    const on = places.get(row);
    return on === undefined ? [] : [{ track, places: on, cuts: cutsBy(track.song?.placements ?? [], held, on) }];
  });
  return { by, rows };
}

/** 別のトラックへ移すと消える線の数。中身のまだ届いていないものがあれば null。 */
function linesLost(project: Project, members: readonly Member[], { rows }: By): number | null {
  if (rows === 0) return 0;
  const tracks = songTracks(project).map(({ track }) => track);
  let lost = 0;
  for (const { own, row } of members) {
    const [clip, to] = [contentOf(project, own.clip.id), tracks[row + rows]];
    if (clip === null || to === undefined) return null;
    lost += (clip.envelopes ?? []).filter(({ target }) => storedIn(to, target) === undefined).length;
  }
  return lost;
}

/** 失うものを、全部のトラックを合わせて 1 つの言葉で。何も失わなければ null。線が消えるか分からなければ、そう言う。 */
export function groupLoss(project: Project, members: readonly Member[], { by, rows }: GroupLanding): string | null {
  const lost = linesLost(project, members, by);
  const lines = lost === null ? "線があれば、先に無いつまみの分は消える" : lost > 0 && `線 ${lost} 本が消える`;
  const parts = [cutText(rows.flatMap(({ cuts }) => cuts)), lines].filter((part) => typeof part === "string");
  return parts.length === 0 ? null : parts.join("・");
}

/** 行き先に出す言葉。いくつ動かすかは、いつも言う: 見えていない行のものも動く。 */
export function groupWords(
  project: Project,
  members: readonly Member[],
  landing: GroupLanding,
  copies: boolean,
): string {
  const { rows } = landing.by;
  const parts = [
    `${members.length} 個を${copies ? "写す" : "動かす"}`,
    rows !== 0 && `${Math.abs(rows)} つ${rows < 0 ? "上" : "下"}のトラックへ`,
    groupLoss(project, members, landing),
  ];
  return parts.filter((part) => typeof part === "string").join("・");
}

/** 見せていた行き先へ、動かすか写す。 */
export const groupCommand = (placements: PlacementsRef, { beats, rows }: By, copies: boolean): ScreenCommand => ({
  type: copies ? "placements_copy" : "placements_move",
  placements,
  beats,
  tracks: rows,
});
