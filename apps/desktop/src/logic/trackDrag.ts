// トラックの列を並べ替えるドラッグと、キーでの 1 つずつの移動。DOM に依存しない。
//
// グループは、中身 (入れ子も) ごと動く (アプリの決まりは crates/aoto-core/src/track_places.rs。答え合わせ: src/test/trackMoves.test.ts)。離れて並んでいた中身は、そこで
// 1 つながりになる。画面は、離してから答えが来るまで、同じ並びを先に描く。
import type { Project, Track, TrackId, View } from "../types";
import type { Intent } from "./action";
import { whole } from "./onWay";
import { insideOf } from "./routing";

/** トラックの並び。 */
export type TrackOrder = readonly TrackId[];

/** 一緒に動くもの: 掴んだトラックと、グループならその中身。 */
interface Block {
  track: TrackId;
  /** 掴んだときの並び。 */
  order: TrackOrder;
  /** 一緒に動くトラック (並びの順)。 */
  moving: TrackOrder;
}

/** 掴んだところからこれだけ動くまでは、押しただけ (px)。離れて並ぶ中身は、見出しを押しただけで寄ったりしない。 */
const SLACK = 4;

/** ドラッグ中の並べ替え。離したときに 1 度だけ送る。 */
export interface TrackDrag extends Block {
  /** 掴んだ横の位置。1 度でも動いたら null。 */
  from: number | null;
  /** 離したら入るところ: このトラックの前。`end` は、いちばん右。動かないところなら null。 */
  before: TrackId | "end" | null;
}

/** 列 1 つの、画面での横の範囲。 */
export interface ColumnBox {
  track: TrackId;
  left: number;
  right: number;
}

export const trackOrder = ({ tracks }: Pick<Project, "tracks">): TrackOrder => tracks.map(({ id }) => id);
const same = (a: TrackOrder, b: TrackOrder): boolean => a.join() === b.join();
/** 並びは、まるごと 1 つ (src/logic/onWay.ts)。 */
export const TRACK_ORDER = whole<TrackOrder>(same);

/** トラックを `order` の順に並べたもの。もう `order` なら、もとのまま。 */
export function tracksInOrder(view: View, order: TrackOrder): View {
  const { project } = view;
  if (same(trackOrder(project), order)) return view;
  const tracks = order.flatMap((id) => project.tracks.filter((track) => track.id === id));
  return { ...view, project: { ...project, tracks } };
}

/** いまの並びと、`track` と一緒に動くもの。 */
function blockOf(tracks: readonly Track[], track: TrackId): Block {
  const inside = new Set([track, ...insideOf(tracks, track).map(({ track: own }) => own.id)]);
  const order = trackOrder({ tracks: [...tracks] });
  return { track, order, moving: order.filter((id) => inside.has(id)) };
}

/** `track` を、横 `x` で掴んだところ。 */
export const grabTrack = (tracks: readonly Track[], track: TrackId, x: number): TrackDrag => ({
  ...blockOf(tracks, track),
  from: x,
  before: null,
});

/** 掴んだときの並びと中身が、まだそのままか。 */
export const isStill = ({ track, order, moving }: Block, tracks: readonly Track[]): boolean => {
  const now = blockOf(tracks, track);
  return same(now.order, order) && same(now.moving, moving);
};

const others = ({ order, moving }: Block): TrackOrder => order.filter((id) => !moving.includes(id));

/** 残りの `at` 番め (0 始まり) の前に入れた並びと、送るもの。並びが変わらないなら null。送る直前に、並びか中身が変わっていたら、送らない。 */
function placed(block: Block, at: number): { to: TrackOrder; move: Intent } | null {
  const to = others(block).toSpliced(at, 0, ...block.moving);
  if (same(to, block.order)) return null;
  const move: Intent = ({ tracks }) =>
    isStill(block, tracks) ? { type: "track_move", track: { id: block.track }, position: at + 1 } : null;
  return { to, move };
}

const placeOf = (block: Block, before: TrackId | "end"): number =>
  before === "end" ? others(block).length : others(block).indexOf(before);

/** ポインターが横 `x` にある。列の真ん中より左なら、その列の前。一緒に動く列の上なら、そのうしろの、動かない列の前。 */
export function hoverTrack(drag: TrackDrag, x: number, columns: readonly ColumnBox[]): TrackDrag {
  if (drag.from !== null && Math.abs(x - drag.from) < SLACK) return drag;
  const right = columns.slice(columns.findIndex((own) => x < (own.left + own.right) / 2));
  const under = columns.some((own) => x < (own.left + own.right) / 2) ? right : [];
  const before = under.find(({ track }) => !drag.moving.includes(track))?.track ?? "end";
  return { ...drag, from: null, before: placed(drag, placeOf(drag, before)) === null ? null : before };
}

/** 離したときの並びと、送るもの。どこにも入らないなら null。 */
export const dropTrack = (drag: TrackDrag): { to: TrackOrder; move: Intent } | null =>
  drag.before === null ? null : placed(drag, placeOf(drag, drag.before));

/** 1 つ左 (`-1`)・右 (`1`) へ動かす。グループなら、中身ごと、隣の動かないトラックの向こうへ。端なら、することがない。 */
export const nudgeTrack =
  (track: TrackId, by: 1 | -1): Intent =>
  (project) => {
    const block = blockOf(project.tracks, track);
    const first = block.order.findIndex((id) => block.moving.includes(id));
    const at = first + by;
    if (first === -1 || at < 0 || at > others(block).length) return null;
    return placed(block, at)?.move(project) ?? null;
  };

/** `track` を複製したあとの、その写し: 写しは、もとの並びのまま、もとのいちばんうしろのすぐ右に入る。 */
export function copyOf(tracks: readonly Track[], track: TrackId): TrackId | null {
  const { order, moving } = blockOf(tracks, track);
  const last = order.findLastIndex((id) => moving.includes(id));
  return order[last + 1 + moving.indexOf(track)] ?? null;
}
