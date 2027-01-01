// 絵を読む依頼への、台本の答え。
import type { ReadRequest } from "../src/logic/request";
import type { ReadAnswer } from "../src/types";
import type { Stage } from "./stage";

/** 台本にある、読み込んである音の波形の絵。 */
export function readBy(current: Stage, request: ReadRequest): ReadAnswer | null {
  const { document, revision } = current.view;
  if (request.op === "clip_tempo") {
    const { scene } = request;
    const id = typeof scene === "object" && "clip" in scene ? scene.clip : null;
    const heard = current.tempos.find(({ clip }) => clip === id);
    return heard === undefined ? null : { document, revision, clip_tempo: heard.tempo };
  }
  // 頼まれた範囲のものだけを答える。全体の絵は、範囲のものより前にある。
  const { asset } = request;
  if (request.op === "table_outline") {
    const drawn = current.tables.find(({ asset: of }) => typeof asset !== "number" && of === asset.id);
    return drawn === undefined ? null : { document, revision, table_outline: drawn };
  }
  const { part } = request;
  const found = current.outlines.find(
    ({ asset: of, span }) =>
      typeof asset !== "number" && of === asset.id && (!part || (span.start === part.start && span.end === part.end)),
  );
  return found === undefined ? null : { document, revision, sample_outline: found };
}
