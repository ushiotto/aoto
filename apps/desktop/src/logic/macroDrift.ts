// マクロの位置と、先の値のずれ。DOM に依存しない。
import type { Macro, MacroTarget } from "../types";
import { valueOf } from "./devices";
import type { ChainHost } from "./host";
import { targetRows } from "./macros";
import { reached } from "./macroKnobs";
import { positionOf } from "./paramValue";

/** つまみの目盛りの上で、これより離れていれば、ずれている (32-bit の丸めは、ずれに数えない)。 */
const DRIFT = 0.0005;

/** マクロの置くところに、いま無い先。比べるのは覚えている値で、エンベロープや LFO が動かして聞こえている値ではない。 */
export function drifted({ devices }: Pick<ChainHost, "devices">, { value, targets }: Macro): readonly MacroTarget[] {
  return targets.filter((target) => {
    const device = devices.find(({ id }) => id === target.device);
    const stored = device && valueOf(device, target.param);
    if (typeof stored !== "number") return false;
    const away = positionOf(target.param, stored) - positionOf(target.param, reached(target, value));
    return Math.abs(away) > DRIFT;
  });
}

/** ずれている先のことわり (ツールチップと読み上げに足す)。なければ空。 */
export function driftText(host: ChainHost, macro: Macro): string {
  const away = drifted(host, macro);
  const names = targetRows(host, { ...macro, targets: [...away] }).map(({ name }) => name);
  return names.length === 0 ? "" : `${names.join("、")} が、マクロの位置からずれている。回すと、そろう`;
}
