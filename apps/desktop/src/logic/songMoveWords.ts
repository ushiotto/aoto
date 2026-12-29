// 配置を置くと失うものを、言葉で。DOM に依存しない。
import type { PlacementSummary, Track } from "../types";
import { storedIn } from "./laneValues";
import { cutText } from "./songCut";
import type { Landing, PlaceHold } from "./songMove";

/** 掴むか、キーで動かしている配置。 */
type Held = Pick<PlaceHold, "own" | "home">;

/** `track` へ移すと消える、エンベロープの線の数: 先のつまみが、そこに無いもの。 */
export const linesLost = ({ clip }: PlacementSummary, track: Track): number =>
  (clip.lines ?? []).filter((target) => storedIn(track, target) === undefined).length;

/** 消える線を、言葉で。無ければ null。 */
export const linesText = (lost: number): string | null => (lost === 0 ? null : `線 ${lost} 本が消える`);

const lostAt = ({ own, home }: Held, { track }: Landing) => (track.id === home ? 0 : linesLost(own, track));

/** 置いても、何も失わない。 */
export const losesNothing = (hold: Held, landing: Landing): boolean =>
  landing.refusal === null && landing.cuts.length === 0 && lostAt(hold, landing) === 0;

/** 行き先に出す言葉。失うものも、置けない理由も、トラックが変わることも無ければ null。 */
export function landingWords(hold: Held, landing: Landing): string | null {
  const { track, refusal, cuts } = landing;
  if (refusal !== null) return `${track.name} には置けません: ${refusal}`;
  const parts = [track.id !== hold.home && `→ ${track.name}`, cutText(cuts), linesText(lostAt(hold, landing))];
  const said = parts.filter((part) => typeof part === "string");
  return said.length === 0 ? null : said.join("・");
}
