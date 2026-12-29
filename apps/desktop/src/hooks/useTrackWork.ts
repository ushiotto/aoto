import type { RefObject } from "react";
import type { Action, Intent, ScreenCommand } from "../logic/action";
import type { LocalHandlers } from "../logic/keyFocus";
import { copyOf, nudgeTrack, type TrackOrder } from "../logic/trackDrag";
import { duplicateTrack, trackBeside } from "../logic/trackEdit";
import type { Project, TrackId } from "../types";
import { useLanding } from "./useLanding";
import type { Way } from "./useOnWay";
import { TRACK_ATTRIBUTE, useTrackDrag, type TrackDragging } from "./useTrackDrag";

export interface TrackWork extends TrackDragging {
  /** トラック `id` の列を描く要素に付ける: 掴んでいる印と、入る場所の印。 */
  columnOf: (id: TrackId) => { className: string };
  /** トラック `id` の見出しが引き受けるキー。消すのは、見出しが確かめてから。 */
  keysOf: (id: TrackId) => LocalHandlers;
}

/** トラックの見出しでの並べ替え・複製と、そのあとのフォーカス: いつも、触ったトラックの名前の上に残る。`root` は、列を囲む要素に付ける。 */
export function useTrackWork(
  { tracks }: Project,
  way: Way<TrackOrder>,
  run: (action: Action) => void,
): { root: RefObject<HTMLDivElement | null>; work: TrackWork } {
  const { root, land } = useLanding<HTMLDivElement, TrackId>((columns, at) =>
    at === null ? null : columns.querySelector<HTMLElement>(`[${TRACK_ATTRIBUTE}="${at}"] .track-name`),
  );
  const dragging = useTrackDrag(tracks, way, land);
  /** 送って、画面に出たら、`find` のトラックへフォーカスを移す。 */
  const landing = (alone: ScreenCommand | Intent, find: (after: Project) => TrackId | null) => {
    run({
      alone,
      passed: ({ project: after }) => {
        land(find(after));
      },
    });
  };
  const nudge = (id: TrackId, by: 1 | -1) => () => {
    landing(nudgeTrack(id, by), () => id);
  };
  const keysOf = (id: TrackId): LocalHandlers => ({
    next: () => {
      land(trackBeside(tracks, id, 1));
    },
    previous: () => {
      land(trackBeside(tracks, id, -1));
    },
    move_back: nudge(id, -1),
    move_next: nudge(id, 1),
    duplicate: () => {
      landing(duplicateTrack(id), (after) => copyOf(after.tracks, id));
    },
  });
  const columnOf = (id: TrackId) => {
    const { drag } = dragging;
    const marks = [
      drag?.moving.includes(id) === true ? " dragging" : "",
      drag?.before === id ? " drop-before" : "",
      drag?.before === "end" && tracks.at(-1)?.id === id ? " drop-after" : "",
    ];
    return { className: `column${marks.join("")}`, [TRACK_ATTRIBUTE]: id };
  };
  return { root, work: { ...dragging, columnOf, keysOf } };
}
