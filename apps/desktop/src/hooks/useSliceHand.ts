import { useRef, type RefObject } from "react";
import { withLine, withMoved, withoutLine, type SliceLines } from "../logic/sliceLines";
import {
  dragLine,
  grabLine,
  hopLine,
  isMovable,
  middleOf,
  neighbourLine,
  pressLines,
  stepLine,
  type LineGrab,
  type SliceRow,
} from "../logic/sliceStrip";
import type { Direction } from "../logic/trackCommands";
import { useBound } from "./useBound";
import { useKeyTarget } from "./useKeyTarget";
import { boxOf, useLineDrag, type LineDrag, type Pointer } from "./useLineDrag";

/** 帯の、選んでいる線と、ドラッグと、キー。 */
export interface SliceHand {
  root: RefObject<HTMLDivElement | null>;
  /** 描くもの。掴んでいるあいだは、途中の姿。 */
  row: SliceRow | null;
  /** 選んでいる線の番号 (0 始まり)。 */
  chosen: number | null;
  /** その場所 (フレーム)。 */
  at: number | null;
  grab: LineGrab | null;
  press: (e: Pointer) => void;
  handlers: LineDrag<LineGrab>["handlers"];
  /** 選んだ線 (なければ、はじめの) と次のあいだに足す。隙間がなければ null。 */
  add: (() => void) | null;
  /** 選んだ線を消す。選んでいないか、動かせない線なら null。 */
  remove: (() => void) | null;
  target: ReturnType<typeof useKeyTarget>;
}

/**
 * 切れ目の線を、手で足す・動かす・消す。どれも、画面の線を替えるだけで、アプリには何も送らない。線が替わったら (尋ね直した、クリップが
 * 変わった)、途中のドラッグも、選んだ線も、そこで終わる。
 */
export function useSliceHand(
  row: SliceRow | null,
  keep: (lines: SliceLines) => void,
  hear: (index: number | null) => void,
): SliceHand {
  const root = useRef<HTMLDivElement>(null);
  const [choice, choose] = useBound<{ frame: number }>((own) =>
    row?.held.lines.some(({ frame }) => frame === own.frame) === true ? own : null,
  );
  const index = row?.held.lines.findIndex(({ frame }) => frame === choice?.frame) ?? -1;
  const chosen = index === -1 ? null : index;

  const moveTo = (line: number, to: number | null) => {
    const from = row?.held.lines[line]?.frame;
    if (row === null || from === undefined || to === null) return;
    choose({ frame: to });
    if (to !== from) keep(withMoved(row.held, from, to));
  };
  const addAt = (frame: number) => {
    if (row === null) return;
    choose({ frame });
    keep(withLine(row.held, frame));
  };
  const { drag, grab, handlers } = useLineDrag<LineGrab, LineGrab, null>({
    way: {
      send: (last) => {
        moveTo(last.index, last.to);
      },
    },
    live: (held) => (held.held === row?.held ? held : null),
    to: (held, e, box) => (row === null ? held : dragLine(held, row, e.clientX, box, e.metaKey)),
    drop: (last) => ({ to: last, action: null }),
  });
  const pick = (step: Direction) => () => {
    const next = row && drag === null ? row.held.lines[neighbourLine(row.held, chosen, step)] : undefined;
    if (next !== undefined) choose({ frame: next.frame });
  };
  /** 選んだ線を、`place` の答えるところへ動かす。 */
  const step = (place: (row: SliceRow, index: number) => number | null) => () => {
    if (row !== null && chosen !== null && drag === null) moveTo(chosen, place(row, chosen));
  };
  const free = row && middleOf(row.held, chosen);
  const isFree = chosen !== null && isMovable(row?.held.lines[chosen]);
  const remove = () => {
    if (row !== null && choice !== null && drag === null) keep(withoutLine(row.held, choice.frame));
  };
  return {
    root,
    row: row && drag ? { ...row, held: withMoved(row.held, drag.from, drag.to) } : row,
    chosen,
    at: choice?.frame ?? null,
    grab: drag,
    press: (e) => {
      if (row === null || drag !== null || e.button !== 0) return;
      const hit = pressLines(row, e.clientX, boxOf(e), e.metaKey);
      if (hit === null) return;
      if ("frame" in hit) {
        addAt(hit.frame);
        return;
      }
      const line = row.held.lines[hit.index];
      if (line) choose({ frame: line.frame });
      const next = grabLine(row, hit.index, e.clientX);
      if (next !== null) grab(e, next);
    },
    handlers,
    add:
      free === null
        ? null
        : () => {
            addAt(free);
          },
    remove: isFree ? remove : null,
    target: useKeyTarget({
      next: pick(1),
      previous: pick(-1),
      move_next: step((own, line) => stepLine(own, line, 1, false)),
      move_back: step((own, line) => stepLine(own, line, -1, false)),
      fine_next: step((own, line) => stepLine(own, line, 1, true)),
      fine_back: step((own, line) => stepLine(own, line, -1, true)),
      hop_next: step((own, line) => hopLine(own, line, 1)),
      hop_back: step((own, line) => hopLine(own, line, -1)),
      remove,
      commit: () => {
        hear(chosen);
      },
    }),
  };
}
