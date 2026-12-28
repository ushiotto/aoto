// エンベロープの点の取り違えの性質テスト (src/test/lineWalk.test.tsx) の、アプリ役。
import { samePoints } from "../logic/lanePoints";
import type { EnvelopePoint, Request } from "../types";
import { at, CUTOFF, drawn } from "./laneFixtures";
import { lineWorld, type Line } from "./lineWorld";

/** 並びに Command を当てたあとと、指された点の名札。1 つずつ選ぶので、まるごと書く Command は来ない。 */
function applied(line: Line<EnvelopePoint>, request: Request, name: number) {
  if (request.op !== "dispatch") return null;
  const { command } = request;
  if (command.type === "envelope_set_point") {
    const { point } = command;
    const rest = line.filter(({ beat }) => beat !== point.beat);
    return rest.length < line.length ? null : { line: [...line, { ...point, name }], hit: null };
  }
  if (command.type !== "envelope_move_point" && command.type !== "envelope_remove_point") return null;
  const own = line[command.point - 1];
  if (own === undefined) return null;
  if (command.type === "envelope_remove_point") return { line: line.filter((one) => one !== own), hit: own.name };
  const { beat, value } = command;
  return { line: line.with(command.point - 1, { ...own, beat, value }), hit: own.name };
}

/** アプリが受け取る並びか: 拍の増える順。1 つは残す (残らなければ、エンベロープごと消す Command になる)。 */
const isWhole = (line: readonly EnvelopePoint[]): boolean =>
  line.length > 0 && line.every(({ beat }, index) => index === 0 || beat > (line[index - 1]?.beat ?? 0));

export const pointWorld = () =>
  lineWorld<EnvelopePoint>({
    start: [at(0, 200), at(1, 800), at(2, 400), at(3, 1000)],
    song: (points) => drawn([{ target: CUTOFF, points }]),
    bare: ({ beat, value, shape }) => ({ beat, value, shape }),
    same: (a, b) => samePoints([a], [b]),
    place: ({ beat }) => beat,
    isWhole,
    applied,
  });
