// ラックのマクロの位置を、つまみの値として読み書きする (src/logic/knobs.ts の一部)。回しているあいだ、先のつまみも一緒に動いて見える。
import type { Macro, MacroTarget, Project, Rack } from "../types";
import { gaugeOf } from "./chain";
import { hostsOf } from "./host";
import type { Knobs, Values } from "./knobs";
import { macrosOf, setMacro } from "./macros";
import { macroKey, type Owner } from "./owner";
import { exact } from "./paramValue";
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

/**
 * マクロが `share` のところにあるときの、先の値。式は Rust の `MacroTarget::at` と同じで、答えの表 (`MACRO_REACHES.ts`) と src/test/macroReaches.test.ts が突き合わせる。
 * 画面に出すだけのもの: 書く値は、アプリが決める。
 */
export function reached({ param, from, to }: MacroTarget, share: number): number {
  if (share <= 0) return from;
  if (share >= 1) return to;
  const [start, end, at] = [Math.fround(from), Math.fround(to), Math.fround(share)];
  const logarithmic = gaugeOf(param).scaling === "logarithmic";
  return exact(logarithmic ? start * (end / start) ** at : start + (end - start) * at);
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
