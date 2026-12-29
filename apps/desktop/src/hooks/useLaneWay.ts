import type { Action } from "../logic/action";
import type { Lane } from "../logic/lane";
import { clearDrawn } from "../logic/laneCommands";
import { samePoints, type Points } from "../logic/lanePoints";
import { whole } from "../logic/onWay";
import { useOnWay, type Way } from "./useOnWay";

const LINE = whole<Points>(samePoints);

interface LaneWay {
  lane: Lane;
  way: Way<Points>;
  /** 線を消す。 */
  clear: () => void;
}

/** 答えを待っているもの (離した点、足した点、消した線) を重ねたレーンと、その送り方。欄は、どこでもこれを使う。 */
export function useLaneWay(known: Lane, run: (action: Action) => void): LaneWay {
  const { key, at, length, points } = known;
  const way = useOnWay(`${key} ${at.track} ${at.clip} ${length}`, points, LINE, run);
  const lane = { ...known, points: way.line };
  return {
    lane,
    way,
    clear: () => {
      way.send([], clearDrawn(lane));
    },
  };
}
