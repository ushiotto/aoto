// 選んだワープのマーカーが、いまの並びのどれか。マーカーに ID はないので、決めるのはここだけ: 部品もキーも、番号や場所から
// 自分で推し量らない。React にも DOM にも依存しない。
//
// 答えは 3 つのどれか:
//
// - **確か**: 知っている並びとまるごと同じ (見ていたもの、自分の操作が通ったあとのもの、そこへ Undo で戻ったもの) か、最後に見た姿の
//   マーカー (フレームも拍も同じ) がある。
// - **待っている**: どちらでもないが、送った操作の答えがまだ。決まるまで、選んだまま、何にも届かない。同じ姿のものがまた現れても、
//   戻るのは、知っている並びになったときだけ: 消えたあとに、だれかが同じところへ置いたものかもしれない。
// - **失った**: ほかのだれかが変えた。
//
// 送った先の場所は、通るまで、確かではない: 断られたら忘れる。同じ場所に、だれかが別のマーカーを置くかもしれない。
import type { WarpMarker } from "../types";

type Markers = readonly WarpMarker[];

export const sameMarker = (a: WarpMarker, b: WarpMarker): boolean => a.frame === b.frame && a.beat === b.beat;
export const sameMarkers = (a: Markers, b: Markers): boolean =>
  a === b ||
  (a.length === b.length &&
    a.every((marker, index) => {
      const other = b[index];
      return other !== undefined && sameMarker(marker, other);
    }));

/** 送った移動 1 つ。行く末は、どちらかを 1 度だけ伝える。 */
export interface Attempt {
  /** 通って、並びが `markers` になった。 */
  passed: (markers: Markers) => void;
  /** 通らなかった (断られた・行く末が分からない)。 */
  refused: () => void;
}

export interface MarkerTrail {
  /** `markers` の中の番号 (0 始まり)。確かでなければ null。`held` は、最後に見た姿 (1 度見失ったなら、null)。 */
  locate: (markers: Markers, held: WarpMarker | null) => number | null;
  /**
   * 送る直前の並びの中の番号。ここへ来る並びは、押したときに見ていたものから、自分の操作だけで変わったものなので、
   * 前に送った移動のとおりなら、それが通ったあとの姿 (答えは、まだここに伝わっていない)。
   */
  locateSending: (markers: Markers, held: WarpMarker) => number | null;
  /** 並び `markers` の `index` のマーカーを `next` にする操作を、いま送った。 */
  send: (markers: Markers, index: number, next: WarpMarker) => Attempt;
  /** 送った移動の答えを待っているか。 */
  isWaiting: () => boolean;
}

/** ある並びと、その中の番号。 */
interface Lineup {
  markers: Markers;
  index: number;
}
/** 覚えておく並びの数。古いものは忘れる (そこまで Undo で戻ると、選んでいないことになる)。 */
const REMEMBERED = 128;

const indexIn = (lineups: readonly Lineup[], markers: Markers): number | null =>
  lineups.find((one) => sameMarkers(one.markers, markers))?.index ?? null;
const placeOf = (markers: Markers, held: WarpMarker): number | null => {
  const index = markers.findIndex((marker) => sameMarker(marker, held));
  return index === -1 ? null : index;
};

export function createTrail(): MarkerTrail {
  let known: readonly Lineup[] = [];
  let sent: readonly Lineup[] = [];
  const remember = (markers: Markers, index: number) => {
    if (indexIn(known, markers) === null) known = [...known, { markers, index }].slice(-REMEMBERED);
  };
  return {
    locate: (markers, held) => indexIn(known, markers) ?? (held && placeOf(markers, held)),
    locateSending: (markers, held) => indexIn(known, markers) ?? indexIn(sent, markers) ?? placeOf(markers, held),
    send(markers, index, { frame, beat }) {
      const next = { frame, beat };
      const trying = { markers: markers.with(index, next), index };
      remember(markers, index);
      sent = [...sent, trying];
      const settle = () => {
        sent = sent.filter((one) => one !== trying);
      };
      return {
        passed(now) {
          settle();
          const own = now[index];
          if (own !== undefined && sameMarker(own, next)) remember(now, index);
        },
        refused: settle,
      };
    },
    isWaiting: () => sent.length > 0,
  };
}
