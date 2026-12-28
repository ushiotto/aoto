// エンベロープの点の取り違えの性質テストの画面: アプリ役の並びを描く欄 1 つ。400 px が 4 拍。
import { LanePlot } from "../components/LanePlot";
import { useLane } from "../hooks/useLane";
import { useLaneWay } from "../hooks/useLaneWay";
import { laneNow, type Lane } from "../logic/lane";
import { deletePoints, raisePoints, stepPoints } from "../logic/laneCommands";
import type { EnvelopePoint } from "../types";
import { CUTOFF, laneFor } from "./laneFixtures";
import type { DeskProps } from "./lineDesk";

const LANE: Lane = laneFor(CUTOFF);
export function PointDesk({ view, run, seen }: DeskProps<EnvelopePoint>) {
  const known = laneNow(view.project, LANE) ?? LANE;
  const { lane, way } = useLaneWay(known, run);
  const hand = useLane(lane, () => {}, way);
  const { picked } = hand;
  const keys = () =>
    picked === null
      ? []
      : [
          stepPoints(picked, 1, true),
          stepPoints(picked, -1, true),
          raisePoints(picked, 1, false),
          deletePoints(picked),
        ];
  seen({ line: hand.points, picked: picked?.first ?? null, head: hand.head, keys });
  return <LanePlot lane={lane} hand={hand} />;
}
