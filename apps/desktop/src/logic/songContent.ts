// トラックの曲の並びが、表示 (`View`) にそろっているか。無い並びは null (src/logic/heldSongs.ts が、届くまで読む)。DOM に依存しない。
import type { PlacementSummary, ProjectSummary, SentView, SongSummary, TrackSummary } from "../types";

/**
 * 画面が使う形: 曲の並びは、いつも書いてある (まだ持っていなければ null)。アプリから届いたままの形 ({@link SentView}) では、変わって
 * いない並びは項目ごと無いので、そのままではここに入らない。
 */
type DrawnSong = Omit<SongSummary, "placements"> & { placements: PlacementSummary[] | null };
export type DrawnTrack = Omit<TrackSummary, "song"> & { song?: DrawnSong };
export type DrawnProject = Omit<ProjectSummary, "tracks"> & { tracks: DrawnTrack[] };
export type DrawnView = Omit<SentView, "project"> & { project: DrawnProject };

/** 並びの無いトラックがあるか。 */
export const lacksPlacements = ({ tracks }: DrawnProject): boolean =>
  tracks.some(({ song }) => song?.placements === null);
export const lacksSongs = ({ project }: DrawnView): boolean => lacksPlacements(project);

/** `shown` に無い並びを、同じ文書の同じ番号のものが `incoming` にあれば、足したもの。 */
export function withSongs(shown: DrawnView, incoming: DrawnView): DrawnView {
  if (!lacksSongs(shown) || shown.document !== incoming.document) return shown;
  const songs = new Map(incoming.project.tracks.map(({ id, song }) => [id, song]));
  const tracks = shown.project.tracks.map((track) => {
    const own = songs.get(track.id);
    return own && track.song?.placements === null && own.at === track.song.at ? { ...track, song: own } : track;
  });
  return { ...shown, project: { ...shown.project, tracks } };
}
