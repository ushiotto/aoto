// 切れ目の線の帯: どこに描き、押すと何が起き、掴むとどこまで動くか。DOM に依存しない。
import type { AssetSource, SampleOutline } from "../types";
import { DRAG_THRESHOLD } from "./rollMath";
import { secondsOf, secondsText } from "./sampler";
import { lineRoom, sliceAt, type SliceLine, type SliceLines } from "./sliceLines";
import type { Direction } from "./trackCommands";
import { headsOf, type Heads } from "./waveHeads";
import type { StripBox } from "./warpMarkers";
import { kept, nearHit, nextHit } from "./warpRoom";
import { frameAt, isSeen, shareAt, type WaveWindow } from "./waveWindow";

/** 帯に出すもの。 */
export interface SliceRow extends Heads {
  held: SliceLines;
  source: AssetSource;
  seen: WaveWindow;
}

/** 帯に出すもの。まだ線が無ければ null。 */
export const sliceRow = (
  held: SliceLines | null,
  source: AssetSource,
  { outline, part, seen }: { outline: SampleOutline | null; part: SampleOutline | null; seen: WaveWindow },
): SliceRow | null => (held ? { held, source, seen, ...headsOf(outline, part) } : null);

/** 線を掴める近さ (px)。 */
const REACH = 6;
const reach = ({ seen }: SliceRow, { width }: StripBox) => (width > 0 ? (REACH / width) * (seen.end - seen.start) : 0);

const shownLines = ({ held, seen }: SliceRow) =>
  held.lines.map((line, index) => ({ line, index })).filter(({ line }) => isSeen(seen, line.frame));

/** 帯の `x` を押した: 近くの線か、足すフレーム。近くに打音の頭があれば、その頭に足す (`free` なら、押したところに)。切れないところなら null。 */
export function pressLines(
  row: SliceRow,
  x: number,
  strip: StripBox,
  free: boolean,
): { index: number } | { frame: number } | null {
  if (strip.width <= 0) return null;
  const { seen, hits, held } = row;
  const near = shownLines(row)
    .map(({ line, index }) => ({ index, away: Math.abs(strip.x + shareAt(seen, line.frame) * strip.width - x) }))
    .filter(({ away }) => away <= REACH)
    .toSorted((a, b) => a.away - b.away)[0];
  if (near) return { index: near.index };
  const [low, high] = [Math.max(held.room.start, Math.ceil(seen.start)), Math.min(held.room.end - 1, seen.end)];
  const frame = Math.round(frameAt(seen, (x - strip.x) / strip.width));
  if (frame < low || frame > high) return null;
  const at = (free ? null : nearHit(hits, frame, reach(row, strip), [low, Math.floor(high)])) ?? frame;
  const there = held.lines.findIndex((line) => line.frame === at);
  return there === -1 ? { frame: at } : { index: there };
}

export interface LineGrab {
  /** 掴んだときの線。変わったら、ドラッグは終わる。 */
  held: SliceLines;
  index: number;
  from: number;
  /** 掴んだところ (画面の px)。 */
  x: number;
  to: number;
  onHit: boolean;
}

/** 線を掴む。いつも切れるところは、掴めない。 */
export function grabLine({ held }: SliceRow, index: number, x: number): LineGrab | null {
  const from = held.lines[index]?.frame;
  return from === undefined || lineRoom(held, index) === null ? null : { held, index, from, x, to: from, onHit: false };
}

/** `x` まで動かした。隣は越えない。すぐ近くは、もとの場所ちょうど: 選ぶだけの押しで、線を動かさない。 */
export function dragLine(grab: LineGrab, row: SliceRow, x: number, strip: StripBox, free: boolean): LineGrab {
  const room = lineRoom(grab.held, grab.index);
  if (room === null || strip.width <= 0) return grab;
  if (Math.abs(x - grab.x) < DRAG_THRESHOLD) return { ...grab, to: grab.from, onHit: false };
  const { seen, hits } = row;
  const frame = kept(grab.from + Math.round(((x - grab.x) / strip.width) * (seen.end - seen.start)), room);
  const hit = free ? null : nearHit(hits, frame, reach(row, strip), room);
  return { ...grab, to: hit ?? frame, onHit: hit !== null };
}

/** 左右に 10 ms (`fine` なら 1 ms) 動かした場所。動かせない線なら null。 */
export function stepLine({ held, source }: SliceRow, index: number, direction: Direction, fine: boolean) {
  const [line, room] = [held.lines[index], lineRoom(held, index)];
  if (!line || !room) return null;
  return kept(line.frame + direction * Math.round(source.sample_rate / (fine ? 1000 : 100)), room);
}

/** 次の (前の) 打音の頭。隣を越えるか、次の頭がどれか分からなければ null。 */
export function hopLine({ held, hits, known }: SliceRow, index: number, direction: Direction): number | null {
  const [line, room] = [held.lines[index], lineRoom(held, index)];
  if (!line || !room || line.frame < known.start || line.frame > known.end) return null;
  return nextHit(hits, line.frame, direction, [Math.max(room[0], known.start), Math.min(room[1], known.end)]);
}

/** ボタンで足すところ: 選んだ線 (なければ、はじめの) から始まるスライスの真ん中。隙間がなければ null。 */
export function middleOf(held: SliceLines, index: number | null): number | null {
  const slice = sliceAt(held, index ?? 0);
  if (slice === null) return null;
  const middle = Math.round((slice.start + slice.end) / 2);
  return middle > slice.start && middle < slice.end ? middle : null;
}

/** 隣の線の番号。何も選んでいなければ、進む向きの、端のもの。 */
export const neighbourLine = ({ lines }: SliceLines, index: number | null, step: Direction): number =>
  Math.max(0, Math.min(lines.length - 1, (index ?? (step === 1 ? -1 : lines.length)) + step));

/** 線の絵: 見えている線の、動かせるものか、いつも切れるところ。座標は、幅 1000・高さ `height`。 */
export const linesPath = (row: SliceRow, isFixed: boolean, height: number): string =>
  shownLines(row)
    .filter(({ line }) => line.fixed === isFixed)
    .map(({ line }) => `M${(shareAt(row.seen, line.frame) * 1000).toFixed(2)} 0v${height}`)
    .join("");

export const placeText = (frame: number, source: AssetSource): string =>
  secondsText(secondsOf({ ...source, frames: frame }));

/** 要素にする線の数の上限 (1,024 本まであるので)。 */
const MARKS = 64;

/** 読み上げる・目立たせる線: 見えているうちの、選んだもののまわり。 */
export function lineMarks(row: SliceRow, chosen: number | null) {
  const near = shownLines(row);
  const at = near.findIndex(({ index }) => index === chosen);
  const start = Math.max(0, Math.min(near.length - MARKS, at - MARKS / 2));
  return near.slice(start, start + MARKS).map(({ line, index }) => ({
    number: index + 1,
    chosen: index === chosen,
    left: `${shareAt(row.seen, line.frame) * 100}%`,
    label: `${index + 1} 枚め、${placeText(line.frame, row.source)} から${line.fixed ? " (動かせない)" : ""}`,
  }));
}

export const isMovable = (line: SliceLine | undefined): boolean => line?.fixed === false;
