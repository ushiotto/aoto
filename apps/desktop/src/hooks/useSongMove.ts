import type { Action } from "../logic/action";
import { MOVED, type Spot } from "../logic/songLaid";
import {
  gripPlace,
  landingOf,
  livePlace,
  movePlacement,
  pullPlace,
  sameLanding,
  type Moving,
  type PlaceHold,
  type Pointed,
} from "../logic/songMove";
import { rowFrom, SONG_ROW, songTracks } from "../logic/songSight";
import { landingWords, losesNothing } from "../logic/songMoveWords";
import { songRows, type SongRowShown } from "../logic/songRows";
import type { ClipId, Track, View } from "../types";
import { boxOf, useLineDrag, type LineDrag, type Pointer } from "./useLineDrag";
import { useOnWay } from "./useOnWay";
import type { SongHand } from "./useSongHand";

export interface SongMove {
  /** 見えている行。離して答えを待っている配置は、もう行き先にある。`chosen` は、選んでいる配置のクリップ。 */
  rows: (range: { from: number; to: number }, chosen: ClipId | undefined, waiting: Moving | null) => SongRowShown[];
  moving: Moving | null;
  press: (track: Track, e: Pointer) => void;
  handlers: LineDrag<PlaceHold>["handlers"];
}

/** 曲の配置を、掴んで動かす。動かさずに離せば、選ぶ。離したときにだけ、見せていた行き先へ、1 つ送る。 */
export function useSongMove(
  view: View,
  hand: SongHand,
  select: (at: Pick<Spot, "track" | "clip">) => void,
  run: (action: Action) => void,
): SongMove {
  const { project, document } = view;
  const { seen, width, stage } = hand;
  const scale = { seen, width, signature: project.transport.time_signature };
  const way = useOnWay(document, project.tracks, MOVED, run);
  const tracks = way.line;
  /** ポインターの下の行。並んだ行の外 (目盛りの上、下の欄) なら、もとの行。 */
  const pointed = (hold: PlaceHold, e: Pointer, box: DOMRect): Pointed => {
    const { top = 0, bottom = 0 } = stage.current?.getBoundingClientRect() ?? {};
    const isInside = e.clientY >= top + SONG_ROW && e.clientY < bottom;
    const rows = isInside ? Math.floor((e.clientY - box.top) / SONG_ROW) : 0;
    const track = rowFrom(project, hold.home, rows);
    return { x: e.clientX - box.left, y: e.clientY, track, fine: e.metaKey, low: e.clientY > bottom - 2 * SONG_ROW };
  };
  const { drag, grab, handlers } = useLineDrag<Spot, PlaceHold>({
    way,
    live: (hold) => livePlace(hold, tracks),
    to: (hold, e, box) => pullPlace(hold, pointed(hold, e, box)),
    drop: (last) => {
      const { clip } = last.own;
      if (last.to === null) {
        select({ track: last.home, clip: clip.id });
        return null;
      }
      const landing = landingOf(last, tracks, scale);
      if (landing?.refusal !== null) return null;
      // すばやく離すと、まだ描いていないところへ置く。何かを失うなら、見せていないので、置かない。
      if (!sameLanding(landing, shown) && !losesNothing(project, last, landing)) return null;
      const { track, start, end } = landing;
      return { to: { track: track.id, clip: clip.id, start, end }, action: { alone: movePlacement(last, landing) } };
    },
  });
  const shown = drag && landingOf(drag, tracks, scale);
  const moving = shown && {
    ...shown,
    words: landingWords(project, drag, shown),
    row: songTracks(project).findIndex(({ track }) => track.id === shown.track.id),
    low: drag.to?.low === true,
  };
  const lifted = drag?.to ? drag.own.clip.id : undefined;
  return {
    moving,
    rows: (range, chosen, waiting) => songRows(view, { tracks, lifted, moving: moving ?? waiting }, chosen, range),
    press: (track, e) => {
      const { left } = boxOf(e);
      const hold = e.button === 0 ? gripPlace(tracks, track, { x: e.clientX - left, y: e.clientY }, scale) : null;
      if (hold !== null) grab(e, hold);
    },
    handlers,
  };
}
