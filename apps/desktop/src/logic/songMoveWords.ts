// 配置を置くと失うものを、言葉で。DOM に依存しない。
import type { Project } from "../types";
import { contentOf } from "./clips";
import { storedIn } from "./lane";
import { cutText } from "./songCut";
import type { Landing, PlaceHold } from "./songMove";

/** 掴むか、キーで動かしている配置。 */
type Held = Pick<PlaceHold, "own" | "home">;

/** 別のトラックへ移すと消える、エンベロープの線。中身がまだ届いていなければ、数は言えない。 */
function linesLost(project: Project, { own, home }: Held, { track }: Landing): string | null {
  if (track.id === home) return null;
  const clip = contentOf(project, own.clip.id);
  if (clip === null) return "線があれば、先に無いつまみの分は消える";
  const lost = (clip.envelopes ?? []).filter(({ target }) => storedIn(track, target) === undefined).length;
  return lost === 0 ? null : `線 ${lost} 本が消える`;
}

/** 置いても、何も失わない。線が消えるかどうか分からなければ、失うかもしれないので false。 */
export const losesNothing = (project: Project, hold: Held, landing: Landing): boolean =>
  landing.refusal === null && landing.cuts.length === 0 && linesLost(project, hold, landing) === null;

/** 行き先に出す言葉。失うものも、置けない理由も、トラックが変わることも無ければ null。 */
export function landingWords(project: Project, hold: Held, landing: Landing): string | null {
  const { track, refusal, cuts } = landing;
  if (refusal !== null) return `${track.name} には置けません: ${refusal}`;
  const parts = [track.id !== hold.home && `→ ${track.name}`, cutText(cuts), linesLost(project, hold, landing)];
  const said = parts.filter((part) => typeof part === "string");
  return said.length === 0 ? null : said.join("・");
}
