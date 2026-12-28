// エンベロープの点の指し方。点に ID はないので番号で指すしかないが、番号だけでは何のことか決まらない: 並びが替われば、別の点を指す。
// だから、番号は、見ていた並びと一緒にしか持てない ({@link PickedPoints})。点を動かす・消す Command は、これからしか作れない。
import type { Project } from "../types";
import { laneNow, type Lane } from "./lane";
import { samePoints, shownCount, type Points, type PointSpan } from "./lanePoints";
import type { LfoPart } from "./lfo";
import type { NoteChoice } from "./noteChoice";
import type { Quantizing } from "./quantize";
import type { SeenMarker } from "./warpCommands";

/**
 * 選んでいるあいだに、自分の操作が並びを変えてきた跡。どの姿でも、同じ番号は同じ点を指す (点は隣を越えず、増えも減りもしない)。
 * ここにない並びは、ほかのだれかが作ったもの: 点の数が同じでも、番号は別の点を指す。
 */
export interface Trail {
  /** 見ていた並びか、そこから自分の操作だけで行ける並びか。 */
  knows: (points: Points) => boolean;
  /** 並びを `points` にする操作を、いま送った。通ったと分かるまでも、自分のもの。通らなかったら、忘れる。 */
  send: (points: Points) => Attempt;
}
/** 送った操作 1 つ。行く末は、どちらかを 1 度だけ伝える。 */
interface Attempt {
  passed: () => void;
  /** 通らなかった (断られた・行く末が分からない)。同じ並びを、だれかがあとから作っても、自分のものではない。 */
  refused: () => void;
}
/** 覚えておく姿の数。古いものは忘れる (そこまで Undo で戻ると、選んでいないことになる)。 */
const REMEMBERED = 128;

/** 並び `seen` を見て始める跡。足した点なら、それがある並びをまだ見ていないので、何も知らないところから始める。 */
export function trailFrom(...seen: readonly Points[]): Trail {
  let known = seen;
  let sent: readonly Points[] = [];
  const has = (points: Points) => known.some((one) => samePoints(one, points));
  // 同じ表示を何度も描くので、1 度くらべた並びは、そのとき同じだったものを覚える。
  const found = new WeakMap<Points, Points>();
  return {
    knows(now) {
      const before = found.get(now);
      if (before !== undefined && (known.includes(before) || sent.includes(before))) return true;
      const own = [...known, ...sent].find((one) => samePoints(one, now));
      if (own !== undefined) found.set(now, own);
      return own !== undefined;
    },
    send(points) {
      const trying = [...points];
      sent = [...sent, trying];
      const settle = () => {
        sent = sent.filter((one) => one !== trying);
      };
      return {
        passed() {
          settle();
          if (!has(trying)) known = [...known, trying].slice(-REMEMBERED);
        },
        refused: settle,
      };
    },
  };
}

/** 点のある並びと、その中の続いた点。{@link PickedPoints.in} でしか作れない: 番号だけからも、ほかのものの番号を書き換えても、型が通らない。 */
export class PickedPoints implements PointSpan {
  /** 番号が指すレーン。その `points` の中の番号。 */
  readonly lane: Lane;
  readonly first: number;
  readonly last: number;
  /** どの選択か。替わったら、Undo の段も分かれる (src/logic/action.ts の `Steps`)。 */
  readonly within: object;
  readonly #trail: Trail;

  private constructor(lane: Lane, { first, last }: PointSpan, trail: Trail, within: object) {
    this.lane = lane;
    this.first = first;
    this.last = last;
    this.within = within;
    this.#trail = trail;
  }

  /** `lane` の点 `span`。並びが、見ていたものでも自分が変えたものでもなければ・点がクリップの中になければ、null。 */
  static in(lane: Lane, span: PointSpan, trail: Trail, within: object): PickedPoints | null {
    const { first, last } = span;
    const there = first >= 0 && first <= last && last < shownCount(lane.points, lane.length);
    return there && trail.knows(lane.points) ? new PickedPoints(lane, span, trail, within) : null;
  }

  /** いまのレーンでの、同じ点。クリップ・先・長さが違う、並びがほかのだれかに変えられたなら null。 */
  now(lane: Lane | null): PickedPoints | null {
    const { key, at, length } = this.lane;
    if (lane === null || lane.key !== key || lane.at.clip !== at.clip || lane.length !== length) return null;
    return PickedPoints.in(lane, this, this.#trail, this.within);
  }

  /** いまの中身での、同じ点。 */
  of(project: Project): PickedPoints | null {
    return this.now(laneNow(project, this.lane));
  }

  /** 自分の操作が、これから並びを `points` にする (点は、同じ順のまま)。 */
  becomes(points: Points): Attempt {
    return this.#trail.send(points);
  }
}

/** フォーカスのある部品の中で、選んでいるもの。どれも、なければ null。 */
export interface Chosen {
  /** エンベロープの欄の点。 */
  picked?: PickedPoints | null;
  /** ワープの帯のマーカー。 */
  marker?: SeenMarker | null;
  /** ピアノロールのノート。 */
  notes?: NoteChoice | null;
  /** ピアノロールの選択を替える口。`"roll"` なら、フォーカスも、ノートから欄へ移す: 続く矢印が、選んだもの全部に効く。 */
  choose?: ((next: (held: NoteChoice | null) => NoteChoice | null, focus: "roll" | "stay") => void) | undefined;
  /** ピアノロールの、いまのそろえ方。 */
  quantizing?: Quantizing | undefined;
  /** LFO の、動かす値。 */
  lfo?: LfoPart | null;
}
