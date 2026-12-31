import type { CommandError } from "../../types";
import { chainText } from "./chain";
import { envelopeText } from "./envelope";
import { lfoText } from "./lfo";
import type { Names } from "./names";
import { padText } from "./pad";
import { paramText } from "./param";
import { rackText } from "./rack";
import { routingText } from "./routing";
import { warpText } from "./warp";

const INNER = ["chain", "envelope", "invalid_param", "lfo", "pad", "rack", "routing", "warp"] as const;

/** 中の理由を 1 つ持つだけの理由。 */
export type InnerReason = Extract<CommandError, { name: (typeof INNER)[number] }>;
export const isInner = (why: CommandError): why is InnerReason => INNER.some((name) => name === why.name);

/** 中の理由の文。 */
export function innerText(why: InnerReason, names: Names): string {
  switch (why.name) {
    case "chain":
      return chainText(why.of);
    case "envelope":
      return envelopeText(why.of, names);
    case "invalid_param":
      return paramText(why.of);
    case "lfo":
      return lfoText(why.of, names);
    case "pad":
      return padText(why.of, names);
    case "rack":
      return rackText(why.of, names);
    case "routing":
      return routingText(why.of, names);
    case "warp":
      return warpText(why.of);
    default:
      return why satisfies never;
  }
}
