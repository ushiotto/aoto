// シーンの行を並べ替えるドラッグ。DOM に依存しない。
import type { Project, SceneId, View } from "../types";
import type { Intent } from "./action";
import { whole } from "./onWay";

/** シーンの並び。 */
export type SceneOrder = readonly SceneId[];

/** ドラッグ中の並べ替え。離したときに 1 度だけ送る。 */
export interface SceneDrag {
  scene: SceneId;
  /** 掴んだときの並び。変わったら、ドラッグは終わる。 */
  order: SceneOrder;
  /** 離したら入るところ: このシーンの前。`end` は、いちばん下。動かないところなら null。 */
  before: SceneId | "end" | null;
}

/** 行 1 つの、画面での縦の範囲。 */
export interface RowBox {
  scene: SceneId;
  top: number;
  bottom: number;
}

export const orderOf = ({ scenes }: Project): SceneOrder => scenes.map(({ id }) => id);
export const sameOrder = (a: SceneOrder, b: SceneOrder): boolean => a.join() === b.join();
/** 並びは、まるごと 1 つ (src/logic/onWay.ts)。 */
export const ORDER = whole<SceneOrder>(sameOrder);

/** シーンを `order` の順に、どのトラックのクリップも一緒に、並べたもの。もう `order` なら、もとのまま。 */
export function inOrder(view: View, order: SceneOrder): View {
  const { project } = view;
  const now = orderOf(project);
  if (sameOrder(now, order)) return view;
  const from = order.map((id) => now.indexOf(id));
  const turned = <T>(row: readonly T[]): T[] => from.flatMap((at) => row.slice(at, at + 1));
  const tracks = project.tracks.map((track) => ({
    ...track,
    clips: { ...track.clips, list: track.clips.list && turned(track.clips.list) },
  }));
  return { ...view, project: { ...project, scenes: turned(project.scenes), tracks } };
}

/** ポインターが高さ `y` にある。行の真ん中より上なら、その行の前。もとの場所なら、どこにも入らない。 */
export function hoverScene(drag: SceneDrag, y: number, rows: readonly RowBox[]): SceneDrag {
  const before = rows.find(({ top, bottom }) => y < (top + bottom) / 2)?.scene ?? "end";
  const next = drag.order[drag.order.indexOf(drag.scene) + 1] ?? "end";
  const stays = before === drag.scene || before === next;
  return { ...drag, before: stays ? null : before };
}

/** 離したときの並びと、送るもの。どこにも入らないなら null。送る直前に並びが変わっていたら、送らない。 */
export function dropScene({ scene, order, before }: SceneDrag): { to: SceneOrder; move: Intent } | null {
  if (before === null) return null;
  const rest = order.filter((id) => id !== scene);
  const at = before === "end" ? rest.length : rest.indexOf(before);
  return {
    to: rest.toSpliced(at, 0, scene),
    move: (project) =>
      sameOrder(order, orderOf(project)) ? { type: "scene_move", scene: { id: scene }, position: at + 1 } : null,
  };
}
