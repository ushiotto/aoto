import type { Action } from "../logic/action";
import type { Lane } from "../logic/lane";
import { samePoints, type Points } from "../logic/lanePoints";
import { useOnWay, type Way } from "./useOnWay";

/** 答えを待っているもの (離した点、足した点) を重ねたレーンと、その送り方。欄は、どこでもこれを使う。 */
export function useLaneWay(known: Lane, run: (action: Action) => void): { lane: Lane; way: Way<Points> } {
  const { key, at, length, points } = known;
  const way = useOnWay(`${key} ${at.clip} ${length}`, points, samePoints, run);
  return { lane: { ...known, points: way.line }, way };
}
