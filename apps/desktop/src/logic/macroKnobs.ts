// ラックのマクロの位置を、つまみの値として読み書きする (src/logic/knobs.ts の一部)。回しているあいだ、先のつまみも一緒に動いて見える。
import type { Macro, MacroTarget, Project, Rack } from "../types";
import { hostsOf } from "./host";
import type { Knobs, Values } from "./knobs";
import { macrosOf, setMacro } from "./macros";
import { macroKey, type Owner } from "./owner";
import { positionOf, valueAt } from "./paramValue";
import { racksOf } from "./racks";

function findMacro(project: Project, owner: Owner) {
  for (const host of hostsOf(project))
    for (const rack of racksOf(host)) {
      const macro = macrosOf(rack).find(({ id }) => macroKey(id) === owner);
      if (macro !== undefined) return { host, macro };
    }
  return null;
}

export function macroKnobs(project: Project, owner: Owner): Knobs | null {
  const found = findMacro(project, owner);
  return (
    found && {
      read: (param) => (param === "share" ? found.macro.value : undefined),
      set: (_param, value) => setMacro(found.host, found.macro, value),
    }
  );
}

/** マクロが `share` のところにあるときの、先の値。画面に出すだけのもの: 書く値は、アプリが決める (`MacroTarget::at`)。 */
export function reached({ param, from, to }: MacroTarget, share: number): number {
  const [low, high] = [positionOf(param, from), positionOf(param, to)];
  return valueAt(param, low + (high - low) * share, true);
}

/** `all` (古い順) のうち、マクロを回すもののすぐあとに、その先の値を足す。 */
export const withTargets = (project: Project, all: readonly Values[]): readonly Values[] =>
  all.flatMap((one) => {
    const targets = findMacro(project, one.owner)?.macro.targets ?? [];
    return [
      one,
      ...one.values.flatMap(({ value: share }) =>
        targets.map((target) => ({
          owner: target.device,
          values: [{ param: target.param, value: reached(target, share) }],
        })),
      ),
    ];
  });

/** `racks` のマクロを、`positionIn` の答える位置にしたもの。どれも変わらなければ null。 */
export function withPositions(racks: readonly Rack[] = [], positionIn: (macro: Macro) => number): Rack[] | null {
  if (racks.every((rack) => macrosOf(rack).every((macro) => positionIn(macro) === macro.value))) return null;
  const placed = (macro: Macro): Macro => ({ ...macro, value: positionIn(macro) });
  return racks.map((rack) => ({ ...rack, macros: macrosOf(rack).map((macro) => placed(macro)) }));
}
