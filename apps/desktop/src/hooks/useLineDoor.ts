import { useLayoutEffect, useRef } from "react";
import type { LineChange, LineShown } from "../logic/songLine";
import { focusRegion } from "./useFocusKeeper";

const PLOT = "[role=listbox]";
export const focusSong = () => {
  focusRegion(document.querySelector<HTMLElement>("main.song"));
};
/** 線の欄へ。点がまだ届いていなければ、欄そのものへ (届いたら、絵に移る)。 */
export const focusLine = () => {
  const panel = document.querySelector<HTMLElement>(".song-line");
  (panel?.querySelector<HTMLElement>(PLOT) ?? panel)?.focus();
};
const focusClip = () => {
  focusRegion(document.querySelector<HTMLElement>(".roll-place section"));
};

export interface LineDoor {
  /** 開くか、閉じて曲へ戻る。 */
  toggle: () => void;
  /** 開いているクリップの欄へ。 */
  openClip: () => void;
}

/** 下の欄の持ち主を替える口。フォーカスは、替わった先へ持っていく。 */
export function useLineDoor({ open }: LineShown, showLine: (change: LineChange) => void): LineDoor {
  /** 開け閉めを描いたあとで、フォーカスを置くところ。 */
  const next = useRef<(() => void) | null>(null);
  useLayoutEffect(() => {
    next.current?.();
    next.current = null;
  });
  const turn = (to: boolean, focus: () => void) => {
    if (open === to) {
      focus();
      return;
    }
    next.current = focus;
    showLine({ open: to });
  };
  return {
    toggle: () => {
      turn(!open, open ? focusSong : focusLine);
    },
    openClip: () => {
      turn(false, focusClip);
    },
  };
}
