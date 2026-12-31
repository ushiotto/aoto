import {
  droppedFade,
  FADED,
  fadingOf,
  gripFade,
  liveFade,
  pullFade,
  type FadeHold,
  type FadeSpot,
} from "../logic/songFade";
import { BLOCK_TOP } from "../logic/songBlocks";
import type { Moving } from "../logic/songMoving";
import { SONG_ROW } from "../logic/songSight";
import type { Track, View } from "../types";
import { boxOf, useLineDrag, type LineDrag, type Pointer } from "./useLineDrag";
import { useOnWay } from "./useOnWay";
import type { SongWork } from "./useSongChoice";

export interface SongFade {
  /** 引いているフェードと、離して答えを待っているフェードを重ねた表示。無ければ、もとのまま。 */
  view: View;
  /** 引いているあいだの言葉。 */
  moving: Moving | null;
  /** 行の上を押した。フェードの切れ目でなければ、何もせずに false。 */
  press: (track: Track, e: Pointer) => boolean;
  handlers: LineDrag<FadeHold>["handlers"];
}

/** 音の配置の上の角を引いて、フェードを付ける。動かさずに離せば、選ぶ。離したときにだけ、1 つ送る。 */
export function useSongFade({ view, hand, choice, run }: SongWork): SongFade {
  const { project, document } = view;
  const { seen, width, stage } = hand;
  const scale = { seen, width, signature: project.transport.time_signature };
  const way = useOnWay(document, project.tracks, FADED, run);
  const { drag, grab, handlers } = useLineDrag<FadeSpot, FadeHold>({
    way,
    live: (hold) => liveFade(hold, way.line),
    to: (hold, e, box) => {
      const bottom = stage.current?.getBoundingClientRect().bottom ?? 0;
      return pullFade(
        hold,
        { x: e.clientX - box.left, fine: e.metaKey, low: e.clientY > bottom - 2 * SONG_ROW },
        scale,
      );
    },
    drop: (last) => {
      if (last.to === null) choice.select({ track: last.home, clip: last.own.clip.id });
      const dropped = droppedFade(last);
      return dropped && { to: dropped.to, action: { alone: dropped.alone } };
    },
  });
  const spot = drag?.to ?? null;
  const tracks = spot === null ? way.line : FADED.put(way.line, spot);
  return {
    view: tracks === project.tracks ? view : { ...view, project: { ...project, tracks } },
    moving: drag && fadingOf(project, drag),
    press: (track, e) => {
      // ⇧ と ⌘ は、選ぶものを足す・外す。
      if (e.button !== 0 || e.shiftKey || e.metaKey) return false;
      const box = boxOf(e);
      const point = { x: e.clientX - box.left, down: e.clientY - box.top - BLOCK_TOP };
      const hold = gripFade(track, point, scale);
      return hold !== null && grab(e, hold);
    },
    handlers,
  };
}
