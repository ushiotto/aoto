// トラックの曲の並びが、表示 (`View`) にそろっているか。無い並びは null (src/logic/heldSongs.ts が、届くまで読む)。DOM に依存しない。
import type {
  Asset,
  AssetState,
  PlacementSummary,
  ProjectSummary,
  SampleState,
  SentView,
  SongSummary,
  TimeSignature,
  TrackSummary,
  TransportSettings,
} from "../types";
import type { Timed } from "./timed";

/**
 * 画面が使う形: 曲の並びは、いつも書いてある (まだ持っていなければ null)。アプリから届いたままの形 ({@link SentView}) では、変わって
 * いない並びは項目ごと無いので、そのままではここに入らない。
 */
type DrawnSong = Omit<SongSummary, "placements"> & { placements: PlacementSummary[] | null };
export type DrawnTrack = Omit<TrackSummary, "song"> & { song?: DrawnSong };
/** 拍子は、どこのものかを言って読む (src/logic/timed.ts)。 */
type DrawnTransport = Omit<TransportSettings, "time_signature"> & { time_signature: Timed<TimeSignature> };
/** 音声ファイルの並びは、書き換えない: 並びごとに 1 度だけ作る索引 (src/logic/soundIndex.ts) で引く。 */
export type DrawnProject = Omit<ProjectSummary, "tempo" | "transport" | "tracks" | "assets"> & {
  tempo: Timed<number>;
  transport: DrawnTransport;
  tracks: DrawnTrack[];
  assets?: readonly Asset[];
};
export type DrawnView = Omit<SentView, "project" | "samples" | "asset_files"> & {
  project: DrawnProject;
  samples?: readonly SampleState[];
  asset_files?: readonly AssetState[];
};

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
