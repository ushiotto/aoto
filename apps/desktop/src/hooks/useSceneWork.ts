import type { RefObject } from "react";
import type { Action, Intent, ScreenCommand } from "../logic/action";
import type { LocalHandlers } from "../logic/keyFocus";
import { duplicateScene, insertBelow, nudgeScene, removeScene, sceneAbove, sceneBelow } from "../logic/sceneEdit";
import type { Project, SceneId } from "../types";
import { useLanding } from "./useLanding";
import type { Way } from "./useOnWay";
import type { SceneOrder } from "../logic/sceneDrag";
import { SCENE_ATTRIBUTE, useSceneDrag, type SceneDragging } from "./useSceneDrag";

export interface SceneWork extends SceneDragging {
  /** シーンの行を囲む要素に付ける。 */
  root: RefObject<HTMLDivElement | null>;
  /** シーン `id` の行が引き受けるキー。消すのは、行が確かめてから。 */
  keysOf: (id: SceneId) => LocalHandlers;
  /** 確かめたので、消す。フォーカスは、次の行 (いちばん下なら、前の行) へ。 */
  remove: (id: SceneId, changed: () => void) => void;
}

/** シーンの行の並べ替え・複製・挿す・消すと、そのあとのフォーカス: いつも、触ったシーンの番号の上に残る。 */
export function useSceneWork(project: Project, way: Way<SceneOrder>, run: (action: Action) => void): SceneWork {
  const { root, land } = useLanding<HTMLDivElement, SceneId>((rows, at) =>
    at === null ? null : rows.querySelector<HTMLElement>(`[${SCENE_ATTRIBUTE}="${at}"] .scene-number`),
  );
  const dragging = useSceneDrag(way, land);
  /** 送って、画面に出たら、`find` のシーンへフォーカスを移す。 */
  const landing = (alone: ScreenCommand | Intent, find: (after: Project) => SceneId | null) => {
    run({
      alone,
      passed: ({ project: after }) => {
        land(find(after));
      },
    });
  };
  const nudge = (id: SceneId, by: 1 | -1) => () => {
    landing(nudgeScene(id, by), () => id);
  };
  return {
    ...dragging,
    root,
    keysOf: (id) => ({
      next: () => {
        land(sceneBelow(project, id));
      },
      previous: () => {
        land(sceneAbove(project, id));
      },
      move_up: nudge(id, -1),
      move_down: nudge(id, 1),
      duplicate: () => {
        landing(duplicateScene(id), (after) => sceneBelow(after, id));
      },
      insert: () => {
        landing(insertBelow(id), (after) => sceneBelow(after, id));
      },
    }),
    remove: (id, changed) => {
      const next = sceneBelow(project, id) ?? sceneAbove(project, id);
      run(
        removeScene(id, changed, {
          passed: () => {
            land(next);
          },
        }),
      );
    },
  };
}
