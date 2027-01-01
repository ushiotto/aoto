// 曲の全体の帯: 曲の頭から終わりまでを、窓の幅に縮めた絵と、その上の、見ている範囲の枠。枠を引いて、見ているところを替える。
// 替わるのは画面だけで、依頼にはならない。DOM に依存しない。
import type { PlacementSummary, Project } from "../types";
import { songTracks, spanIn } from "./songSight";
import { tempoOf } from "./songTempo";
import { barHolding, meterOf, type SongMeter } from "./timed";
import { placed, slid, widthOf, type Limits, type Sight } from "./window";

/** 配置を描く高さ (px)。トラックの数によらない: 行で分け合う。 */
export const OUTLINE_HEIGHT = 22;
/** 枠の、いちばん狭い幅 (px)。長い曲を大きく拡大していても、見えて、掴める。 */
export const LEAST_FRAME = 12;
/** 枠の端として掴める、端からの近さ (px)。 */
const EDGE = 5;
/** 端を内側からも掴める、いちばん狭い枠 (px)。これより狭ければ、内側はどこも、枠を動かす。 */
const ROOMY = 24;
/** 縦にこれだけ動かすまでは、拡大も縮小もしない (px)。横に引く手の揺れを、拡大にしない。 */
const STILL = 6;
/** 縦にこれだけ動かすと、幅が半分か 2 倍になる (px)。 */
const DOUBLING = 60;

/**
 * すべてのトラックの配置を、1 本の線画にする (まだ届いていないトラックは、空けておく)。1 行ごとに、同じ点に来るもの・隣り合うものは 1 つにつなぐので、何千並んでいても、長さは幅で
 * 決まる。どんなに短い配置も、1 点は残る。
 */
export function outlineOf(
  songs: readonly (readonly PlacementSummary[] | null)[],
  whole: number,
  width: number,
): string {
  if (width <= 0 || whole <= 0) return "";
  const scale = width / whole;
  const row = OUTLINE_HEIGHT / Math.max(1, songs.length);
  const height = Math.max(1, row > 3 ? row - 1 : row);
  // 1 px より薄い行は、重なりながら、いちばん下まで等しく並ぶ。
  const step = Math.min(row, (OUTLINE_HEIGHT - height) / Math.max(1, songs.length - 1));
  return songs
    .map((song, at) => {
      const top = (at * step).toFixed(2);
      return dotsOf(song ?? [], scale, width)
        .map(({ from, to }) => `M${from} ${top}h${to - from}v${height.toFixed(1)}H${from}z`)
        .join("");
    })
    .join("");
}

/** 配置のある点 (px) のつながり。 */
function dotsOf(song: readonly PlacementSummary[], scale: number, width: number): { from: number; to: number }[] {
  const dots: { from: number; to: number }[] = [];
  for (const { start, end } of song) {
    const from = Math.min(width - 1, Math.floor(start * scale));
    const to = Math.min(width, Math.max(from + 1, Math.ceil(end * scale)));
    const last = dots.at(-1);
    if (last !== undefined && from <= last.to) last.to = Math.max(last.to, to);
    else dots.push({ from, to });
  }
  return dots;
}

/** 見ている範囲の枠 (px)。狭すぎれば広げて、帯の中に収める。 */
export function frameOf(seen: Sight, whole: number, width: number): { left: number; width: number } {
  const wide = Math.min(width, Math.max(LEAST_FRAME, (widthOf(seen) / whole) * width));
  return { left: Math.max(0, Math.min(width - wide, (seen.start / whole) * width)), width: wide };
}

export type Part = "frame" | "start" | "end";

/** 帯の `x` を押したときに掴むところ。枠の外なら null。 */
export function partAt(x: number, { left, width }: { left: number; width: number }): Part | null {
  const inner = width >= ROOMY ? EDGE : 0;
  if (x >= left - EDGE && x < left + inner) return "start";
  if (x > left + width - inner && x <= left + width + EDGE) return "end";
  return x >= left && x <= left + width ? "frame" : null;
}

/** 掴んだところ。`base` は、押したときに見ていた範囲: 動かした先は、いつもここから決める。 */
export interface FrameGrab {
  part: Part;
  base: Sight;
  /** 押したところの拍。 */
  at: number;
  /** 押したところの、窓の中の位置 (px)。 */
  point: { x: number; y: number };
}

/** `at` を真ん中にする。 */
export const centred = (seen: Sight, at: number, whole: number): Sight =>
  placed(at - widthOf(seen) / 2, widthOf(seen), whole);

/** 掴んだところから `across`・`down` (px) だけ引いた先。`perPx` は、帯の 1 px の拍数。押したところへ戻れば、もとの範囲そのもの。 */
export function pulled(
  { part, base, at }: FrameGrab,
  { across, down }: { across: number; down: number },
  perPx: number,
  { closest, whole }: Limits,
): Sight {
  const by = across * perPx;
  const least = Math.min(closest, whole);
  if (part === "start") return across === 0 ? base : { ...base, start: within(0, base.end - least, base.start + by) };
  if (part === "end") return across === 0 ? base : { ...base, end: within(base.start + least, whole, base.end + by) };
  const turn = Math.sign(down) * Math.max(0, Math.abs(down) - STILL);
  if (across === 0 && turn === 0) return base;
  const was = widthOf(base);
  const width = Math.min(whole, Math.max(least, was * 2 ** (-turn / DOUBLING)));
  // 押した拍は、枠の中の同じ割合のところに残る。
  return placed(at + by - ((at - base.start) / was) * width, width, whole);
}
const within = (low: number, high: number, at: number): number => Math.max(low, Math.min(Math.max(low, high), at));

/** 見えている幅の半分だけ、前 (-1) か次 (1) へ。 */
export const halfOn = (seen: Sight, direction: 1 | -1, whole: number): Sight => slid(seen, direction / 2, whole);

/** 範囲の終わりが小節の頭なら、その手前の小節まで、と言う (拍)。 */
const BEFORE = 1e-6;
/** 見ている小節の読み上げ。番号は 1 始まり。 */
export function sightWords({ start, end }: Sight, whole: number, meter: SongMeter): string {
  const barBefore = (beat: number) => barHolding(meter, Math.max(0, beat - BEFORE)).bar;
  const [first, last] = [barHolding(meter, start + BEFORE).bar, barBefore(end)];
  return `小節 ${first === last ? first : `${first}〜${last}`} / 全 ${barBefore(whole)} 小節`;
}

/** 拍 `beats` ごとの、短い縦線 (拍子やテンポの変わるところ)。同じ点に来るものは、1 本に。 */
const ticksAt = (beats: readonly number[], whole: number, width: number, top: number): string =>
  [...new Set(beats.map((beat) => Math.min(width - 1, Math.round((beat / whole) * width))))]
    .map((x) => `M${x}.5 ${top}v4`)
    .join("");

const startsOf = (all: readonly { start: number }[], whole: number): number[] =>
  all.map(({ start }) => start).filter((at) => at > 0 && at < whole);

/** 帯に描くもの。線画は、変わったときにだけ作り直すので、もとの並びのまま渡す。 */
export function overviewOf(project: Project, seen: Sight, whole: number, width: number) {
  const { loop } = project.transport;
  return {
    songs: songTracks(project).map(({ track: { song } }) => (song === undefined ? [] : song.placements)),
    loop: spanIn({ start: 0, end: whole }, width, loop.start, loop.end),
    /** 拍子の変わるところは上の端に、テンポの変わるところは下の端に。 */
    signatures: ticksAt(startsOf(meterOf(project).later, whole), whole, width, 0),
    tempos: ticksAt(startsOf(tempoOf(project), whole), whole, width, 24),
    frame: frameOf(seen, whole, width),
    isWhole: seen.start <= 0 && seen.end >= whole,
  };
}

/** 帯の上の再生位置。1 px ごとの粗さなので、描き直すのは、進んだときだけ。 */
export const headAt = (beats: number, whole: number, width: number): string =>
  `${Math.round(Math.min(1, beats / whole) * (width - 1))}px`;
