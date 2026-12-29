import { useLayoutEffect } from "react";
import type { Arrival } from "../logic/arrival";
import type { SessionState } from "../logic/session";
import { lineWanted } from "../logic/songLine";
import type { View } from "../types";

/** 選んでいるスロットか配置のクリップと、線の欄に出ている線を、持ち主に開かせる。手元に中身があれば、描く前に入る (欄が空になる瞬間を見せない)。
 * 答えるのは、下の欄に出す表示。 */
export function useOpenParts(
  { openClip, openLine }: Pick<Arrival, "openClip" | "openLine">,
  {
    view,
    drawn,
    selected,
    song,
    songLine: line,
  }: Pick<SessionState, "view" | "drawn" | "selected" | "song" | "songLine">,
): View | null {
  useLayoutEffect(() => {
    openClip.want(view, selected);
  }, [openClip, view, selected]);
  useLayoutEffect(() => {
    openLine.want(view, lineWanted(view, { song, line, selected }));
  }, [openLine, view, song, line, selected]);
  // 線の欄のキーは、いつも、いまの表示に対するもの。
  return song && line.open ? view : drawn;
}
