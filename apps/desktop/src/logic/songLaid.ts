// 離して、答えを待っている配置を重ねた曲。DOM に依存しない。
import type { ClipId, PlacementSummary, Track, TrackId } from "../types";
import { placementIn } from "./clips";
import type { Parts } from "./onWay";
import { cutBy } from "./songCut";

/** 配置 1 つが、どこにあるか。 */
export interface Spot {
  track: TrackId;
  clip: ClipId;
  start: number;
  end: number;
}

/** `song` に `own` を置いた並び。分かれた右のクリップの ID は、アプリが決めるので、答えが来るまで、仮の (0 より小さい) 番号。 */
function laid(song: readonly PlacementSummary[], own: PlacementSummary): PlacementSummary[] {
  const cuts = new Map(cutBy(song, own.clip.id, own).map((cut) => [cut.own, cut.left]));
  const all = [own];
  for (const under of song) {
    if (under.clip.id === own.clip.id) continue;
    for (const [at, { start, end }] of (cuts.get(under) ?? [under]).entries()) {
      const id = at === 0 ? under.clip.id : -under.clip.id;
      all.push({ ...under, start, end, clip: { ...under.clip, id } });
    }
  }
  return all.toSorted((a, b) => a.start - b.start);
}

const withSong = (track: Track, change: (song: readonly PlacementSummary[]) => PlacementSummary[]): Track =>
  track.song?.placements ? { ...track, song: { ...track.song, placements: change(track.song.placements) } } : track;

/** 離して、答えを待っている配置を、曲に重ねる。 */
export const MOVED: Parts<Track[], Spot> = {
  own: (tracks, { clip }) => {
    const track = tracks.find((one) => placementIn(one, clip) !== undefined);
    const own = track && placementIn(track, clip);
    return track && own ? { track: track.id, clip, start: own.start, end: own.end } : undefined;
  },
  put: (tracks, { track: to, clip, start, end }) => {
    const own = tracks.map((track) => placementIn(track, clip)).find(Boolean);
    if (!own) return tracks;
    const moved = { ...own, start, end };
    return tracks.map((track) => {
      if (track.id === to) return withSong(track, (song) => laid(song, moved));
      return placementIn(track, clip) ? withSong(track, (song) => song.filter((one) => one.clip.id !== clip)) : track;
    });
  },
  same: (a, b) => a.track === b.track && a.start === b.start && a.end === b.end,
};
