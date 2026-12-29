// 曲の配置を、掴んで動かすこと: 行き先と、そこで切られるもの。見せるのも、離して送るのも、ここで決まる 1 つの行き先から作る。DOM に依存しない。
import type { PlacementSummary, Track, TrackId } from "../types";
import type { ScreenCommand } from "./action";
import { placementIn } from "./clips";
import { DRAG_THRESHOLD, wrongTrack } from "./clipMoves";
import { cutBy, type Cut } from "./songCut";
import type { GroupRow, Member } from "./songGroup";
import { NAMED } from "./songBlocks";
import { placementAt } from "./songPick";
import { beatAt, lineNear, stepOf, type Scale } from "./songRuler";
import { sameSpans } from "./songSpans";
import { shareAt, type Sight } from "./window";

interface Point {
  x: number;
  y: number;
}

/** 配置の端。 */
export type Edge = "start" | "end";
/** 端を掴める、端からの近さ (px)。 */
const GRAB = 5;

/** 掴んでいる配置。 */
export interface PlaceHold {
  own: PlacementSummary;
  home: TrackId;
  /** 掴んだ端。端でなければ null (配置ごと動かす)。 */
  edge: Edge | null;
  /** 押したところ (px) と、その拍。 */
  at: Point & { beat: number };
  /** 一緒に動くもの。選んだいくつもの中の 1 つを掴めば、その全部。端を掴めば、いつもこれ 1 つ。 */
  with: readonly Member[];
  /** ⇧ か ⌘ を押して掴んだ: 動かさずに離せば、選んだものに足す・外す。 */
  adds: boolean;
  /** 掴んだときの、トラックの並び。 */
  tracks: readonly Track[];
  /** いま指しているところ。まだ動かしたことになっていなければ null (離せば、選ぶ)。 */
  to: Pointed | null;
}
/** 指しているところ: 横は px、縦はトラック。 */
export interface Pointed extends Point {
  track: TrackId;
  /** ⌘ を押しているか: 描いてある線ではなく、拍に合わせる。 */
  fine: boolean;
  /** 見えているところの、下の端か: 言葉は、行の上に出す。 */
  low: boolean;
  /** ⌥ を押しているか: 動かさずに、写す。端を掴んでいるときは、見ない。 */
  copies?: boolean;
}

/** いま離したら決まること。 */
export interface Landing {
  track: Track;
  start: number;
  end: number;
  cuts: Cut[];
  /** 置けない理由。置けるなら null。 */
  refusal: string | null;
}

const songOf = ({ song }: Track): readonly PlacementSummary[] => song?.placements ?? [];

/**
 * `track` の行の `point` を押した。そこに 1 つの箱として描いてある配置を掴む。無ければ null。答えを待っている配置から分かれた、番号の
 * まだ決まらないものは、掴めない。`tracks` は、描いている並び。
 */
export function gripPlace(tracks: readonly Track[], home: Track, point: Point, scale: Scale): PlaceHold | null {
  const clip = placementAt(songOf(home), scale, point.x);
  const own = clip === null || clip < 0 ? undefined : placementIn(home, clip);
  if (!own) return null;
  const at = { ...point, beat: beatAt(point.x, scale) };
  return { own, home: home.id, edge: edgeAt(own, point.x, scale), at, with: [], adds: false, tracks, to: null };
}

/** `x` (px) が、配置の端か。名前の出ない狭さなら、どこも端ではない (動かせなくなる)。見えていない端も、掴めない。 */
function edgeAt({ start, end }: PlacementSummary, x: number, { seen, width }: Scale): Edge | null {
  const [left, right] = [start, end].map((beat) => shareAt(seen, beat) * width);
  if (left === undefined || right === undefined || right - left < NAMED) return null;
  if (left >= 0 && x - left < GRAB) return "start";
  return right <= width && right - x <= GRAB ? "end" : null;
}

/** `to` まで動かした。少しだけなら、まだ押しただけ。端は、もとのトラックの中でだけ動く。 */
export function pullPlace(hold: PlaceHold, to: Pointed): PlaceHold {
  const { at, edge, home } = hold;
  // 端は、横にだけ動く。
  const far = Math.hypot(to.x - at.x, edge === null ? to.y - at.y : 0);
  if (hold.to === null && far < DRAG_THRESHOLD) return hold;
  return { ...hold, to: edge === null ? to : { ...to, track: home } };
}

/** 掴んだときのままか。トラックの並び・掴んだ配置のトラック・指しているトラックの曲が、ほかから変わったら null: 見せていたものと、違うものを切る。 */
export function livePlace(hold: PlaceHold, tracks: readonly Track[]): PlaceHold | null {
  const same = (id: TrackId) => sameSpans(...byId([hold.tracks, tracks], id));
  const isHeld = hold.tracks === tracks || (sameRows(hold.tracks, tracks) && same(hold.home));
  return isHeld && (hold.to === null || same(hold.to.track)) ? hold : null;
}
const byId = (
  [one, other]: [readonly Track[], readonly Track[]],
  id: TrackId,
): [Track | undefined, Track | undefined] => [
  one.find((track) => track.id === id),
  other.find((track) => track.id === id),
];
const sameRows = (one: readonly Track[], other: readonly Track[]) =>
  one.length === other.length && one.every(({ id }, at) => id === other[at]?.id);

/**
 * いま離したら決まること。動かしていないか、もとのところなら null。始まり (端を掴んでいれば、その端) を、描いてある線に合わせる。横にほとんど
 * 動かしていなければ、線に合っていない配置も、始まりはそのまま (別のトラックへ、まっすぐ移せる)。
 */
export function landingOf(hold: PlaceHold, tracks: readonly Track[], scale: Scale): Landing | null {
  const { own, home, to } = hold;
  const track = to && tracks.find(({ id }) => id === to.track);
  if (!to || !track) return null;
  const span = Math.abs(to.x - hold.at.x) >= DRAG_THRESHOLD ? spanTo(hold, to, scale) : own;
  const { start, end } = span;
  if (track.id === home && start === own.start && end === own.end) return null;
  const refusal = wrongTrack(own.clip, track);
  const held = track.id === home ? own.clip.id : null;
  return { track, start, end, refusal, cuts: refusal === null ? cutBy(songOf(track), held, { start, end }) : [] };
}

/** `to` まで引いたときの、始まりと終わり。端を引いても、線 1 つぶんより短くはならない。 */
export function spanTo({ own, at, edge }: PlaceHold, to: Pointed, scale: Scale): Sight {
  const step = stepOf(scale, to.fine);
  const { start, end } = own;
  const line = lineNear((edge === "end" ? end : start) + beatAt(to.x, scale) - at.beat, step);
  if (edge === null) return { start: line, end: line + end - start };
  if (edge === "start") return { start: Math.max(0, Math.min(line, (Math.ceil(end / step) - 1) * step)), end };
  return { start, end: Math.max(line, (Math.floor(start / step) + 1) * step) };
}

/** 動かしている配置の行き先に、見せるもの。`start` と `end` と `row` は、言葉を添えるところ。 */
export interface Moving extends Sight {
  rows: readonly GroupRow[];
  /** 置けない理由。置けるなら null。 */
  refusal: string | null;
  words: string | null;
  /** 行き先の行 (0 始まり) と、それが見えているところの下の端か。 */
  row: number;
  low: boolean;
}

/** 1 つの配置の行き先の、見せ方。 */
export const movingTo = (
  { track, start, end, cuts, refusal }: Landing,
  told: Pick<Moving, "words" | "row" | "low">,
): Moving => ({ ...told, start, end, refusal, rows: [{ track, places: [{ start, end }], cuts }] });

export const sameLanding = (a: Landing | null, b: Landing | null): boolean =>
  a === b || (a?.track.id === b?.track.id && a?.start === b?.start && a?.end === b?.end);

/** 配置を、見せていた行き先へ動かすか、見せていた端まで縮める・延ばす。 */
export function movePlacement(
  { own, home, edge }: Pick<PlaceHold, "own" | "home" | "edge">,
  { track, start, end }: Landing,
): ScreenCommand {
  const which = { track: { id: home }, placement: { clip: own.clip.id } };
  if (edge !== null) return { type: "arrange_trim", ...which, start, end };
  return { type: "arrange_move", ...which, start, to_track: track.id === home ? null : { id: track.id } };
}
