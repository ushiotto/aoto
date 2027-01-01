// 曲の画面の、見ている範囲 (拍) と、上の目盛り。範囲は画面だけのもの: プロジェクトにも Undo にも CLI にも入らない。DOM に依存しない。
import { lacksPlacements, lacksSongs } from "./songContent";
import type { Project, Track, View, TrackId } from "../types";
import { barOf, lineAfter, linesFrom, linesIn, lineUnder, NARROWEST, type Line } from "./songLines";
import { shareAt, type Sight } from "./window";
import { meterOf, signatureAt, type SongMeter } from "./timed";

/** いちばん拡大したときの、1 拍の幅 (px)。 */
export const CLOSEST_BEAT = 200;
/** 短い曲でも、これだけの小節は見せる。 */
const FEWEST_BARS = 8;

/** 行の高さ (px)。src/styles.css の --song-row-h と同じ。 */
export const SONG_ROW = 28;

/** 曲に配置を置けるトラックと、その番号 (1 始まり)。リターンとグループには、置けない。 */
export const songTracks = ({ tracks }: Project): { track: Track; number: number }[] =>
  tracks
    .map((track, at) => ({ track, number: at + 1 }))
    .filter(({ track: { role } }) => role === "track" || role === "audio");

/** `home` の行から、下へ `rows` 行のトラック。行の無いところなら、もとのトラック。 */
export function rowFrom(project: Project, home: TrackId, rows: number): TrackId {
  const all = songTracks(project).map(({ track }) => track.id);
  return all[all.indexOf(home) + rows] ?? home;
}

/** どのトラックにも配置が無いか。まだ届いていない曲があるうちは、言わない。 */
export const isSongEmpty = (view: View): boolean =>
  !lacksSongs(view) && songTracks(view.project).every(({ track }) => track.song === undefined);

/** 曲の終わり (拍)。何も置いていなければ頭。まだ届いていない曲があれば、分からないので null。 */
export function endOfSong(project: Project): number | null {
  if (lacksPlacements(project)) return null;
  // 配置は始まりの順で、重ならない: トラックの終わりは、最後のもの。
  const last = Math.max(0, ...project.tracks.map(({ song }) => song?.placements?.at(-1)?.end ?? 0));
  return barAfter(last, meterOf(project));
}

/** `beat` か、そのうしろの、最初の小節の頭。 */
function barAfter(beat: number, meter: SongMeter): number {
  const bars = { meter, bars: 1 };
  const under = lineUnder(bars, beat);
  return under === beat ? beat : lineAfter(bars, beat);
}

/** 曲の全体 (拍): いちばんうしろの配置か、入っているループの終わりまでを、小節に切り上げたもの。 */
export function songEnd(project: Project): number {
  const {
    tracks,
    transport: { loop },
  } = project;
  let end = loop.enabled ? loop.end : 0;
  // 配置は始まりの順で、重ならない: 終わりは、最後のものだけを見ればよい。
  for (const { song } of tracks) end = Math.max(end, song?.placements?.at(-1)?.end ?? 0);
  const meter = meterOf(project);
  return Math.max(FEWEST_BARS * barOf(signatureAt(meter, 0)), barAfter(end, meter));
}

/** `seen` を、いまの曲の長さ `whole` に合わせる。null (動かしていない) なら、曲の全体。 */
export function sightIn(seen: Sight | null, whole: number): Sight {
  if (seen === null) return { start: 0, end: whole };
  const width = Math.min(whole, seen.end - seen.start);
  const start = Math.max(0, Math.min(whole - width, seen.start));
  return start === seen.start && width === seen.end - seen.start ? seen : { start, end: start + width };
}

/** 目盛りの線 1 本。 */
export interface Mark extends Line {
  /** 番号を書く幅が、次の線か右の端までにあるか。 */
  fits: boolean;
  /** 左の端からの場所 (px)。 */
  left: number;
}

/** 見えている目盛り。 */
export function marksIn(seen: Sight, width: number, meter: SongMeter): Mark[] {
  if (width <= 0) return [];
  const placed = linesFrom(linesIn(seen, width, meter), seen.start, seen.end)
    .map(({ beat, bar }) => ({ beat, bar, left: shareAt(seen, beat) * width }))
    // 右の端の線は、枠と重なる。
    .filter(({ left }) => width - left >= 1);
  return placed.map(({ beat, bar, left }, at) => {
    const room = (placed[at + 1]?.left ?? width) - left;
    // 線の間は、ちょうど NARROWEST のこともある。
    return { beat, bar, left, fits: room > NARROWEST - 1e-3 };
  });
}

/** 区間 `from` から `to` の、見えているところ (px)。まったく見えなければ null。 */
export function spanIn(seen: Sight, width: number, from: number, to: number): { left: number; width: number } | null {
  const [left, right] = [Math.max(0, shareAt(seen, from)), Math.min(1, shareAt(seen, to))];
  return right > left ? { left: left * width, width: (right - left) * width } : null;
}

/** 見えている区間 (px)。狭いものどうしが、すき間の見えないほど近ければ、1 つに: 何千並んでいても、描く数は幅で決まる。 */
export function spansIn(
  seen: Sight,
  width: number,
  all: readonly Sight[],
  narrow: number,
): { left: number; width: number }[] {
  const drawn: { left: number; width: number }[] = [];
  for (const { start, end } of all) {
    const span = spanIn(seen, width, start, end);
    if (span === null) continue;
    const last = drawn.at(-1);
    const isNear = last !== undefined && span.left - (last.left + last.width) < NEAR;
    if (last !== undefined && isNear && Math.min(last.width, span.width) < narrow)
      last.width = span.left + span.width - last.left;
    else drawn.push(span);
  }
  return drawn;
}
/** すき間の見えない近さ (px)。 */
const NEAR = 3;

/**
 * 行 `row` (0 始まり) の区間に添える言葉の場所。行の並ぶ、スクロールする要素の中での位置。行のすぐ下か、`low` なら上の端に合わせる。横は、左の
 * 半分にある区間なら左の端から、右の半分なら右の端まで: どちらへも、はみ出さない。
 */
export function wordsAt(
  { row, low }: { row: number; low: boolean },
  span: { left: number; width: number } | null,
  width: number,
): { top: number; left?: string; right?: number } {
  // 上に目盛りの 1 行がある。
  const top = (row + (low ? 1 : 2)) * SONG_ROW;
  const left = span?.left ?? 0;
  const right = Math.max(0, width - left - (span?.width ?? width));
  return left <= right || span === null ? { top, left: `calc(var(--song-head-w) + ${left}px)` } : { top, right };
}

/** 再生位置の線の、左の端。見ている範囲の外なら、空。 */
export function headLeft(seen: Sight, width: number, beats: number): string {
  const share = shareAt(seen, beats);
  return share < 0 || share > 1 ? "" : `${(share * width).toFixed(1)}px`;
}

/** 再生位置を、1 拍ごとの粗さで。 */
export const roughBeat = (beats: number): string => beats.toFixed(0);
