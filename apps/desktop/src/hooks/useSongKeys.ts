import { useRef, type RefObject } from "react";
import type { Action } from "../logic/action";
import { lineBeside, seekTo } from "../logic/songRuler";
import type { View } from "../types";
import { useKeyTarget } from "./useKeyTarget";
import { usePlaceNow } from "./usePlayhead";
import type { SongHand } from "./useSongHand";
import { useSongPick, type Choosing, type SongPick } from "./useSongPick";

export type { Choosing } from "./useSongPick";

/** 曲の画面が引き受けるキーの操作: 拡大・縮小・全体と、前・次の線への頭出しと、配置を選ぶこと。頭出しは、続けて押せば、答えを待たずに線 1 つずつ進む。曲の終わりで止まる。 */
export function useSongKeys(
  view: View,
  choice: Choosing,
  hand: SongHand,
  box: RefObject<HTMLElement | null>,
  run: (action: Action) => void,
): { pick: SongPick; target: ReturnType<typeof useKeyTarget> } {
  const pick = useSongPick(view, choice, hand, box, run);
  const { seen, width, end, reveal } = hand;
  const now = usePlaceNow(view);
  /** 頭出しを送って、まだ答えの来ていない、いちばん新しい位置。 */
  const aimed = useRef<{ beat: number } | null>(null);
  const go = (direction: 1 | -1) => () => {
    const { beats, rolling } = now();
    const scale = { seen, width, signature: view.project.transport.time_signature };
    const waiting = aimed.current;
    const from = waiting === null ? { beats, rolling } : { beats: waiting.beat, rolling: false };
    const beat = lineBeside(from, direction, scale, end);
    if (beat === null) return;
    const own = { beat };
    const settle = () => {
      if (aimed.current === own) aimed.current = null;
    };
    aimed.current = own;
    run({ alone: seekTo(beat), passed: settle, refused: settle });
    // 線は、見えているところの外へも進む。
    reveal(beat);
  };
  const target = useKeyTarget({
    zoom_in: hand.zoomIn,
    zoom_out: hand.zoomOut,
    zoom_whole: hand.whole,
    line_back: go(-1),
    line_next: go(1),
    pick_back: pick.step("back"),
    pick_next: pick.step("next"),
    pick_up: pick.step("up"),
    pick_down: pick.step("down"),
    // 選んでいるあいだだけ、Enter と Escape と Delete を引き受ける。
    ...(pick.own !== null && { commit: pick.open, cancel: pick.giveUp, remove: pick.remove }),
  });
  return { pick, target };
}
