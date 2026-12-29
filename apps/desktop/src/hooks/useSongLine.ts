import { useLayoutEffect, useRef, type RefObject } from "react";
import { songLaneOf, type Lane } from "../logic/lane";
import { lineView, type LineChange, type LineShown, type LineView } from "../logic/songLine";
import type { HostId } from "../logic/slots";
import { markStep } from "../logic/songSight";
import type { Sight } from "../logic/window";
import { useKeyTarget } from "./useKeyTarget";
import { focusLine, focusSong } from "./useLineDoor";
import type { Choosing, SongWork } from "./useSongChoice";

export interface LineDesk extends Pick<SongWork, "view" | "hand" | "run">, Pick<Choosing, "selected"> {
  line: LineShown;
  /** 点を読めない理由。 */
  unread: string | null;
  showLine: (change: LineChange) => void;
  /** 見せているトラックの、配置のあるところ。 */
  bands: readonly Sight[];
  /** 右の欄を開いているトラックか、マスター。閉じていれば null。 */
  host: HostId | null;
  showChain: (host: HostId | null) => void;
  /** 欄を閉じて、クリップの欄を出す。 */
  close: () => void;
}

interface SongLine {
  root: RefObject<HTMLElement | null>;
  target: ReturnType<typeof useKeyTarget>;
  /** 見せるトラックと値。値が 1 つも無ければ null。 */
  shown: LineView | null;
  lane: Lane | "unread";
  /** 別の線に替わったら、選んでいる点も打ちかけも持ち越さない。 */
  key: string;
}

/** 線の欄に描くものと、そこで効くキー。 */
export function useSongLine({ view: { project }, line, selected, hand, close }: LineDesk): SongLine {
  const { seen, width } = hand;
  const shown = lineView(project, line, selected);
  const step = markStep(seen, width, project.transport.time_signature);
  const lane = (shown && songLaneOf(project, shown.track, shown.value.key, { sight: seen, step })) ?? "unread";
  const root = useRef<HTMLElement>(null);
  const isHere = lane !== "unread";
  useLayoutEffect(() => {
    if (isHere && document.activeElement === root.current) focusLine();
  }, [isHere]);
  const target = useKeyTarget({
    toggle_line: close,
    cancel: focusSong,
    zoom_in: hand.zoomIn,
    zoom_out: hand.zoomOut,
    zoom_whole: hand.whole,
  });
  return { root, target, shown, lane, key: shown === null ? "" : `${shown.track.id} ${shown.value.key}` };
}
