import type { Action } from "../logic/action";
import { inOrder, type SceneOrder } from "../logic/sceneDrag";
import { tracksInOrder, type TrackOrder } from "../logic/trackDrag";
import type { View } from "../types";
import type { Way } from "./useOnWay";
import { useSceneOrder } from "./useSceneDrag";
import { useTrackOrder } from "./useTrackDrag";

/** マス目の描く姿: 離して、答えを待っている、シーンとトラックの並べ替えを重ねたもの。 */
export function useGridOrder(
  known: View,
  run: (action: Action) => void,
): { view: View; scenes: Way<SceneOrder>; tracks: Way<TrackOrder> } {
  const scenes = useSceneOrder(known, run);
  const tracks = useTrackOrder(known, run);
  return { view: tracksInOrder(inOrder(known, scenes.line), tracks.line), scenes, tracks };
}
