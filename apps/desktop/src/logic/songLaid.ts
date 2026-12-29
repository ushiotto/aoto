// 離して、答えを待っている配置を重ねた曲。DOM に依存しない。
import type { ClipId, PlacementSummary, Track, TrackId } from "../types";
import type { Parts } from "./onWay";
import { cutsBy } from "./songCut";

/** 配置 1 つが、どこにあるか。 */
export interface Spot {
  track: TrackId;
  clip: ClipId;
  start: number;
  end: number;
}

/** `song` に `moved` (始まりの順で、重ならない) を置いた並び。分かれた右のクリップの ID は、アプリが決めるので、答えが来るまで、仮の (0 より小さい) 番号。 */
function laid(song: readonly PlacementSummary[], moved: readonly PlacementSummary[], held: ReadonlySet<ClipId>) {
  const cuts = new Map(cutsBy(song, held, moved).map((cut) => [cut.own, cut.left]));
  const all = [...moved];
  for (const under of song) {
    if (held.has(under.clip.id)) continue;
    for (const [at, { start, end }] of (cuts.get(under) ?? [under]).entries()) {
      const id = at === 0 ? under.clip.id : -under.clip.id - (at - 1) / MAX_PARTS;
      all.push({ ...under, start, end, clip: { ...under.clip, id } });
    }
  }
  return all.toSorted((a, b) => a.start - b.start);
}
/** 1 つの配置が分かれる数より大きい: 仮の番号が、別のクリップのものと重ならない。 */
const MAX_PARTS = 2 ** 16;

const isSame = (a: Spot, b: Spot) => a.clip === b.clip && a.track === b.track && a.start === b.start && a.end === b.end;

/** `spots` のクリップの、いまのところ。 */
function found(
  tracks: readonly Track[],
  spots: readonly Spot[],
): Map<ClipId, { track: TrackId; own: PlacementSummary }> {
  const wanted = new Set(spots.map(({ clip }) => clip));
  const all = tracks.flatMap(({ id, song }) =>
    (song?.placements ?? [])
      .filter(({ clip }) => wanted.has(clip.id))
      .map((own) => [own.clip.id, { track: id, own }] as const),
  );
  return new Map(all);
}

/** 離して、答えを待っている配置 (いっぺんに動かしたもの) を、曲に重ねる。 */
export const MOVED: Parts<Track[], readonly Spot[]> = {
  own: (tracks, spots) => {
    const at = found(tracks, spots);
    const now = spots.flatMap(({ clip }) => {
      const here = at.get(clip);
      return here === undefined ? [] : [{ track: here.track, clip, start: here.own.start, end: here.own.end }];
    });
    return now.length === spots.length ? now : undefined;
  },
  put: (tracks, spots) => {
    const at = found(tracks, spots);
    if (at.size === 0) return tracks;
    const held = new Set(at.keys());
    const homes = new Set(Array.from(at.values(), ({ track }) => track));
    return tracks.map((track) => {
      const { id, song } = track;
      const moved = spots
        .filter((spot) => spot.track === id)
        .flatMap(({ clip, start, end }) => {
          const own = at.get(clip)?.own;
          return own === undefined ? [] : [{ ...own, start, end }];
        })
        .toSorted((a, b) => a.start - b.start);
      if (!song?.placements || (moved.length === 0 && !homes.has(id))) return track;
      return { ...track, song: { ...song, placements: laid(song.placements, moved, held) } };
    });
  },
  same: (a, b) => a.length === b.length && a.every((one, at) => b[at] !== undefined && isSame(one, b[at])),
  isSeen: (now, seen) => {
    const known = new Map<ClipId, Spot[]>();
    for (const one of seen.flat()) known.set(one.clip, [...(known.get(one.clip) ?? []), one]);
    return now.every((one) => known.get(one.clip)?.some((other) => isSame(one, other)) === true);
  },
};
