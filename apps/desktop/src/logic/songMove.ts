// 曲の配置を、掴んで動かすこと: 行き先と、そこで切られるもの。見せるのも、離して送るのも、ここで決まる 1 つの行き先から作る。DOM に依存しない。
import type { PlacementSummary, Project, Track, TrackId } from "../types";
import type { ScreenCommand } from "./action";
import { contentOf, placementIn } from "./clips";
import { DRAG_THRESHOLD, wrongTrack } from "./clipMoves";
import { storedIn } from "./lane";
import { cutBy, cutText, type Cut } from "./songCut";
import { placementAt } from "./songPick";
import { beatAt, lineNear, stepOf, type Scale } from "./songRuler";
import { songTracks } from "./songSight";
import { sameSpans } from "./songSpans";

interface Point {
  x: number;
  y: number;
}

/** 掴んでいる配置。 */
export interface PlaceHold {
  own: PlacementSummary;
  home: TrackId;
  /** 押したところ (px) と、その拍。 */
  at: Point & { beat: number };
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
  return own ? { own, home: home.id, at: { ...point, beat: beatAt(point.x, scale) }, tracks, to: null } : null;
}

/** `to` まで動かした。少しだけなら、まだ押しただけ。 */
export const pullPlace = (hold: PlaceHold, to: Pointed): PlaceHold =>
  hold.to === null && Math.hypot(to.x - hold.at.x, to.y - hold.at.y) < DRAG_THRESHOLD ? hold : { ...hold, to };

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

/** `home` の行から、下へ `rows` 行のトラック。行の無いところなら、もとのトラック。 */
export function rowFrom(project: Project, home: TrackId, rows: number): TrackId {
  const all = songTracks(project).map(({ track }) => track.id);
  return all[all.indexOf(home) + rows] ?? home;
}

/**
 * いま離したら決まること。動かしていないか、もとのところなら null。始まりを、描いてある線に合わせる。横にほとんど動かしていなければ、線に
 * 合っていない配置も、始まりはそのまま (別のトラックへ、まっすぐ移せる)。
 */
export function landingOf({ own, home, at, to }: PlaceHold, tracks: readonly Track[], scale: Scale): Landing | null {
  const track = to && tracks.find(({ id }) => id === to.track);
  if (!to || !track) return null;
  const isAside = Math.abs(to.x - at.x) >= DRAG_THRESHOLD;
  const start = isAside ? lineNear(own.start + beatAt(to.x, scale) - at.beat, stepOf(scale, to.fine)) : own.start;
  if (track.id === home && start === own.start) return null;
  const end = start + own.end - own.start;
  const refusal = wrongTrack(own.clip, track);
  const held = track.id === home ? own.clip.id : null;
  return { track, start, end, refusal, cuts: refusal === null ? cutBy(songOf(track), held, { start, end }) : [] };
}

/** 動かしている配置の行き先に、見せるもの。 */
export interface Moving extends Landing {
  words: string | null;
  /** 行き先の行 (0 始まり) と、それが見えているところの下の端か。 */
  row: number;
  low: boolean;
}

export const sameLanding = (a: Landing | null, b: Landing | null): boolean =>
  a === b || (a?.track.id === b?.track.id && a?.start === b?.start);

/** 別のトラックへ移すと消える、エンベロープの線。中身がまだ届いていなければ、数は言えない。 */
function linesLost(project: Project, { own, home }: PlaceHold, { track }: Landing): string | null {
  if (track.id === home) return null;
  const clip = contentOf(project, own.clip.id);
  if (clip === null) return "線があれば、先に無いつまみの分は消える";
  const lost = (clip.envelopes ?? []).filter(({ target }) => storedIn(track, target) === undefined).length;
  return lost === 0 ? null : `線 ${lost} 本が消える`;
}

/** 置いても、何も失わない。線が消えるかどうか分からなければ、失うかもしれないので false。 */
export const losesNothing = (project: Project, hold: PlaceHold, landing: Landing): boolean =>
  landing.refusal === null && landing.cuts.length === 0 && linesLost(project, hold, landing) === null;

/** 行き先に出す言葉。失うものも、置けない理由も、トラックが変わることも無ければ null。 */
export function landingWords(project: Project, hold: PlaceHold, landing: Landing): string | null {
  const { track, refusal, cuts } = landing;
  if (refusal !== null) return `${track.name} には置けません: ${refusal}`;
  const parts = [track.id !== hold.home && `→ ${track.name}`, cutText(cuts), linesLost(project, hold, landing)];
  const said = parts.filter((part) => typeof part === "string");
  return said.length === 0 ? null : said.join("・");
}

/** 配置を、見せていた行き先へ動かす。 */
export const movePlacement = ({ own, home }: PlaceHold, { track, start }: Landing): ScreenCommand => ({
  type: "arrange_move",
  track: { id: home },
  placement: { clip: own.clip.id },
  start,
  to_track: track.id === home ? null : { id: track.id },
});
