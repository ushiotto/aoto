// 曲の画面で、配置をいくつも選ぶこと。画面だけの状態で、プロジェクトにも Undo にも入らない。DOM に依存しない。
import type { ClipId, PlacementSummary, PlacementsRef, Project, Track, TrackId } from "../types";
import { isPlaced, type Chosen, type Placed } from "./slots";
import { firstAfter } from "./songBlocks";
import { songTracks } from "./songSight";

/** 選んでいる 2 つ以上の配置。そのうち 1 つ (`selected`) が、下の欄に開いている。 */
export interface Several {
  clips: ReadonlySet<ClipId>;
}

/** 選び直した結果: 開くものと、いくつもなら、その全部。 */
export interface Chose {
  open: Placed | null;
  several: Several | null;
}

const songOf = ({ song }: Track): readonly PlacementSummary[] => song?.placements ?? [];

/** 曲の配置すべて。行の順、始まりの順。 */
export const everyPlaced = (project: Project): Placed[] =>
  songTracks(project).flatMap(({ track }) => songOf(track).map(({ clip }) => ({ track: track.id, clip: clip.id })));

/** `all` を選ぶ。`open` がその中にあれば開いたまま、無ければ、はじめのものを開く。 */
export function chose(all: readonly Placed[], open: Chosen | null): Chose {
  const kept = all.find(({ clip }) => isPlaced(open) && open.clip === clip);
  const clips = new Set(all.map(({ clip }) => clip));
  return { open: kept ?? all[0] ?? null, several: clips.size > 1 ? { clips } : null };
}

/** いま選んでいるもの。 */
export function chosenNow(project: Project, selected: Chosen | null, several: Several | null): Placed[] {
  if (!isPlaced(selected)) return [];
  const isChosen = ({ clip }: Placed) => (several === null ? clip === selected.clip : several.clips.has(clip));
  return everyPlaced(project).filter((one) => isChosen(one));
}

/** `at` を足して、それを開く。もう選んでいれば、外す。 */
export function toggled(now: readonly Placed[], at: Placed, open: Chosen | null): Chose {
  const left = now.filter(({ clip }) => clip !== at.clip);
  return left.length < now.length ? chose(left, open) : chose([...now, at], at);
}

/** 残っているもの。開いているものが、選んだ中に無くなれば、いくつも選んでいるのは終わる。減っていなければ、同じもの。 */
export function liveSeveral(held: Several, project: Project, selected: Chosen | null): Several | null {
  if (!isPlaced(selected) || !held.clips.has(selected.clip)) return null;
  const left = chosenNow(project, selected, held).map(({ clip }) => clip);
  if (left.length === held.clips.size) return held;
  return left.length > 1 && left.includes(selected.clip) ? { clips: new Set(left) } : null;
}

/** `places` から始まる配置 (いま写したもの)。位置は、拍の小数の端数だけ違ってよい。 */
export function startingAt(project: Project, places: readonly { track: TrackId; start: number }[]): Placed[] {
  const all = project.tracks.map(({ id, song }) => [id, song?.placements ?? []] as const);
  const songs = new Map(all);
  return places.flatMap(({ track, start }) => {
    const song = songs.get(track) ?? [];
    const own = song[firstAfter(song, start + CLOSE)];
    return own !== undefined && Math.abs(own.start - start) < CLOSE ? [{ track, clip: own.clip.id }] : [];
  });
}
/** 同じ位置とみなす近さ (拍)。いちばん短い配置より、ずっと短い。 */
const CLOSE = 1e-6;

/** 依頼での指し方。曲の全部なら、名前を並べない。 */
export function namedAs(project: Project, chosen: readonly Pick<Placed, "clip">[]): PlacementsRef {
  if (chosen.length === everyPlaced(project).length) return "all";
  return chosen.map(({ clip }) => ({ clip }));
}

/** 囲み: 行 (0 始まり) と拍の範囲。 */
export interface Framed {
  rows: { from: number; to: number };
  start: number;
  end: number;
}

/** 囲みに触れた配置。 */
export const framedIn = (project: Project, { rows, start, end }: Framed): Placed[] =>
  songTracks(project)
    .slice(rows.from, rows.to + 1)
    .flatMap(({ track }) =>
      songOf(track)
        .filter((own) => own.start < end && own.end > start)
        .map(({ clip }) => ({ track: track.id, clip: clip.id })),
    );

/** 選んだものの、トラックごとのクリップ。 */
export function byTrack(chosen: readonly Placed[]): Map<TrackId, Set<ClipId>> {
  const all = new Map<TrackId, Set<ClipId>>();
  for (const { track, clip } of chosen) all.set(track, (all.get(track) ?? new Set()).add(clip));
  return all;
}
