// トラックの並び (スロット、曲の配置、ドラムのパッド) が、表示 (`View`) にそろっているか。無い並びは null (src/logic/heldLists.ts が、届くまで読む):
// 「まだ分からない」で、空とは違う。DOM に依存しない。
import type {
  Asset,
  ProjectSummary,
  SampleState,
  SentView,
  TimeSignature,
  TrackList,
  TrackSummary,
  TransportSettings,
} from "../types";
import type { DrawnDisk } from "./onDisk";
import type { Timed } from "./timed";

/** 変わったときにだけ届く並び。足すときは、ここに名前を足すと、下と heldLists.ts の、足りないところでコンパイルできなくなる。 */
export type Lists<T extends Pick<TrackSummary, "clips" | "song" | "pads">> = Pick<T, "clips" | "song" | "pads">;
/**
 * 画面が使う形: 並びは、いつも書いてある (まだ持っていなければ null)。アプリから届いたままの形 ({@link SentView}) では、変わって
 * いない並びは項目ごと無いので、そのままではここに入らない。
 */
type Drawn<Sent> = Sent extends TrackList<infer T> ? { at: number; list: T[] | null } : Sent;
type DrawnLists = { [Name in keyof Lists<TrackSummary>]: Drawn<TrackSummary[Name]> };
export type DrawnTrack = Omit<TrackSummary, keyof DrawnLists> & DrawnLists;
/** 拍子は、どこのものかを言って読む (src/logic/timed.ts)。 */
type DrawnTransport = Omit<TransportSettings, "time_signature"> & { time_signature: Timed<TimeSignature> };
/** 音声ファイルの並びは、書き換えない: 並びごとに 1 度だけ作る索引 (src/logic/soundIndex.ts) で引く。 */
export type DrawnProject = Omit<ProjectSummary, "tempo" | "transport" | "tracks" | "assets"> & {
  tempo: Timed<number>;
  transport: DrawnTransport;
  tracks: DrawnTrack[];
  assets?: readonly Asset[];
};
export type DrawnView = Omit<SentView, "project" | "samples" | "on_disk"> & {
  project: DrawnProject;
  samples?: readonly SampleState[];
  /** 前に出していた表示のままであるわけ: 新しい表示が届いたが、選んだクリップのあるところの並びが、まだ分からない。 */
  kept?: "lists";
} & DrawnDisk;

/** スロットの分からないトラックがあるか。 */
const lacksSlots = ({ tracks }: DrawnProject): boolean => tracks.some(({ clips }) => clips.list === null);
/** 曲の分からないトラックがあるか。 */
export const lacksSongs = ({ tracks }: DrawnProject): boolean => tracks.some(({ song }) => song?.list === null);
/** クリップのあるかもしれない並びの、分からないトラックがあるか。 */
export const lacksClips = (project: DrawnProject): boolean => lacksSlots(project) || lacksSongs(project);
/** ドラムのパッドの分からないトラックがあるか。 */
export const lacksPads = ({ tracks }: DrawnProject): boolean => tracks.some(({ pads }) => pads?.list === null);
/** 並びのどれかが無いトラックがあるか。 */
export const lacksLists = (project: DrawnProject): boolean => lacksClips(project) || lacksPads(project);

/** ある番号の並び。 */
interface Listed<T> {
  at: number;
  list?: T[] | null;
}
/** 番号 `own` の並び。無ければ、同じ番号の `known` のもの。それも無ければ null。 */
export const filledFrom = <T>(own: Listed<T>, known: Listed<T> | undefined): { at: number; list: T[] | null } => ({
  at: own.at,
  list: own.list ?? (known?.at === own.at ? (known.list ?? null) : null),
});

/** `shown` に無い並びを、同じ文書の同じ番号のものが `incoming` にあれば、足したもの。 */
export function withLists(shown: DrawnView, incoming: DrawnView): DrawnView {
  if (!lacksLists(shown.project) || shown.document !== incoming.document) return shown;
  const known = new Map(incoming.project.tracks.map((track) => [track.id, track]));
  const tracks = shown.project.tracks.map(({ clips, song, pads, ...track }) => ({
    ...track,
    clips: filledFrom(clips, known.get(track.id)?.clips),
    ...(song && { song: filledFrom(song, known.get(track.id)?.song) }),
    ...(pads && { pads: filledFrom(pads, known.get(track.id)?.pads) }),
  }));
  return { ...shown, project: { ...shown.project, tracks } };
}
