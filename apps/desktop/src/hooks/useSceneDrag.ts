import type { Way } from "./useOnWay";
import {
  dropScene,
  hoverScene,
  ORDER,
  orderOf,
  type RowBox,
  type SceneDrag,
  type SceneOrder,
} from "../logic/sceneDrag";
import type { Action } from "../logic/action";
import type { SceneId, View } from "../types";
import { useLineDrag, type LineDrag, type Pointer } from "./useLineDrag";
import { useOnWay } from "./useOnWay";

/** シーンの行であることを宣言する属性。 */
export const SCENE_ATTRIBUTE = "data-scene";

export interface SceneDragging extends Pick<LineDrag<SceneDrag>, "drag" | "handlers"> {
  begin: (e: Pointer, scene: SceneId) => void;
}

/** 描くシーンの並び。離して、答えを待っている並べ替えも入る。 */
export const useSceneOrder = ({ project, document }: View, run: (action: Action) => void): Way<SceneOrder> =>
  useOnWay(document, orderOf(project), ORDER, run);

const rowsNow = (): RowBox[] =>
  Array.from(document.querySelectorAll(`[${SCENE_ATTRIBUTE}]`), (row) => {
    const { top, bottom } = row.getBoundingClientRect();
    return { scene: Number(row.getAttribute(SCENE_ATTRIBUTE)), top, bottom };
  });

/** シーンの行の並べ替えのドラッグ。マス目の端では、マス目がスクロールする。`moved` は、動いたシーンが画面に出たときに呼ぶ。 */
export function useSceneDrag(way: Way<SceneOrder>, moved: (scene: SceneId) => void): SceneDragging {
  const { drag, grab, handlers } = useLineDrag<SceneOrder, SceneDrag>({
    way,
    live: (held) => (ORDER.same(held.order, way.line) ? held : null),
    to: (held, e) => hoverScene(held, e.clientY, rowsNow()),
    scroll: { list: (e) => e.currentTarget.closest("main"), seen: (held, y) => hoverScene(held, y, rowsNow()) },
    drop: (last) => {
      const dropped = dropScene(last);
      const passed = () => {
        moved(last.scene);
      };
      return dropped && { to: dropped.to, action: { alone: dropped.move, passed } };
    },
  });
  return {
    drag,
    begin: (e, scene) => {
      if (e.button !== 0 || !grab(e, { scene, order: way.line, before: null })) return;
      // WebKit は、押したボタンにフォーカスを移さない。押しただけで、キーがこのシーンに効くように。
      e.currentTarget.focus({ preventScroll: true });
    },
    handlers,
  };
}
