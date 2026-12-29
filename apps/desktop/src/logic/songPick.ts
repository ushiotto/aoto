// 曲の画面で、配置を選ぶこと: 押したところの配置、キーで隣へ、選んだものを見えるようにする。DOM に依存しない。
import type { ClipId, PlacementSummary, Project, Track } from "../types";
import type { ScreenCommand } from "./action";
import { isPlaced, type Chosen, type Placed } from "./slots";
import { placementIn } from "./clips";
import { firstAfter, NAMED, NARROW } from "./songBlocks";
import { songTracks } from "./songSight";
import { placeAt, placed, widthOf, type Sight } from "./window";

/** 見えている範囲と、その幅 (px)。 */
export interface Frame {
  seen: Sight;
  width: number;
}

/** 1 拍の幅 (px)。 */
const scaleOf = ({ seen, width }: Frame): number => width / widthOf(seen);
const lengthOf = ({ start, end }: PlacementSummary): number => end - start;

/** `x` (px) に描いてある配置。何も無いか、狭くて帯にまとまっているものなら null (どれを押したのか、見えていない)。 */
export function placementAt(song: readonly PlacementSummary[], frame: Frame, x: number): ClipId | null {
  const beat = placeAt(frame.seen, x / Math.max(1, frame.width));
  const own = song[firstAfter(song, beat)];
  return own !== undefined && own.start <= beat && lengthOf(own) * scaleOf(frame) >= NARROW ? own.clip.id : null;
}

/** 選んでいる配置と、そのトラック。スロットを選んでいるか、もう無ければ null。 */
export function pickedIn(project: Project, chosen: Chosen | null): { track: Track; own: PlacementSummary } | null {
  if (!isPlaced(chosen)) return null;
  const track = project.tracks.find(({ id }) => id === chosen.track);
  const own = track && placementIn(track, chosen.clip);
  return own ? { track, own } : null;
}

const pick = (track: Track, own: PlacementSummary | undefined): Placed | null =>
  own === undefined ? null : { track: track.id, clip: own.clip.id };
const songOf = ({ song }: Track): readonly PlacementSummary[] => song?.placements ?? [];

/** 拍 `beat` にあるか、いちばん近い配置。 */
function nearest(song: readonly PlacementSummary[], beat: number): PlacementSummary | undefined {
  const after = firstAfter(song, beat);
  const [before, next] = [song[after - 1], song[after]];
  if (before === undefined || next === undefined) return next ?? before;
  return next.start - beat <= beat - before.end ? next : before;
}

/** 選んでいるものから、どちらへ: 同じトラックの前・次の配置か、上・下の、配置のあるトラックの、いちばん近い配置。 */
export type Step = "back" | "next" | "up" | "down";

/**
 * キーで動いた先。端なら null。何も選んでいなければ (スロットか、もう無い配置を選んでいても)、どの向きでも、選んでいるトラックか
 * いちばん上のトラックの、見えている範囲のはじめに近い配置。
 */
export function stepFrom(project: Project, chosen: Chosen | null, step: Step, seen: Sight): Placed | null {
  const tracks = songTracks(project)
    .map(({ track }) => track)
    .filter((track) => songOf(track).length > 0);
  const now = pickedIn(project, chosen);
  if (now === null) {
    const track = tracks.find(({ id }) => id === chosen?.track) ?? tracks[0];
    return track === undefined ? null : pick(track, nearest(songOf(track), seen.start));
  }
  const { track, own } = now;
  if (step === "back" || step === "next") {
    const song = songOf(track);
    return pick(track, song[song.indexOf(own) + (step === "next" ? 1 : -1)]);
  }
  const other = tracks[tracks.indexOf(track) + (step === "down" ? 1 : -1)];
  return other === undefined ? null : pick(other, nearest(songOf(other), own.start));
}

/** 選んでいる配置を消したあとに選ぶもの: 同じトラックの次の配置、無ければ前。`going` (消すと送って、答えを待っているもの) は飛ばす。ほかに無ければ null。 */
export function besidePicked(project: Project, chosen: Chosen | null, going: ReadonlySet<ClipId>): Placed | null {
  const now = pickedIn(project, chosen);
  if (now === null) return null;
  const song = songOf(now.track);
  const at = song.indexOf(now.own);
  const stays = ({ clip }: PlacementSummary) => !going.has(clip.id);
  return pick(
    now.track,
    song.slice(at + 1).find((own) => stays(own)) ?? song.slice(0, at).findLast((own) => stays(own)),
  );
}

/** 配置を、曲から消す。 */
export const removePlacement = ({ track, clip }: Placed): ScreenCommand => ({
  type: "arrange_remove",
  track: { id: track },
  placement: { clip },
});

/** 配置 `own` が 1 つの箱として見える範囲。もう読めるだけ見えていれば、そのまま。帯にまとまる狭さなら、名前の出る幅まで拡大する。 */
export function framing(own: PlacementSummary, { seen, width }: Frame, whole: number): Sight {
  const scale = scaleOf({ seen, width });
  const long = lengthOf(own);
  const isBox = long * scale >= NARROW;
  const visible = (Math.min(own.end, seen.end) - Math.max(own.start, seen.start)) * scale;
  // 端に少しだけ出ているものは、見えているうちに入れない。
  if (isBox && visible >= Math.min(NAMED, long * scale) - 1e-6) return seen;
  const wide = isBox ? widthOf(seen) : Math.min(widthOf(seen), (long * width) / NAMED);
  // 見えている範囲より長い配置は、始まりから見せる。
  return placed(long >= wide ? own.start : (own.start + own.end - wide) / 2, wide, whole);
}
