import type { ComponentProps } from "react";
import type { MacroWork } from "../hooks/useMacroWork";
import type { ChainHost } from "../logic/host";
import { driftText } from "../logic/macroDrift";
import { lossText, macroViews } from "../logic/macros";
import type { RackLine } from "../logic/racks";
import type { DroppedMacroTarget } from "../types";
import { MacroDrawer } from "./MacroDrawer";
import { MacroKnob } from "./MacroKnob";

interface Props extends Pick<ComponentProps<typeof MacroKnob>, "run" | "grasp"> {
  host: ChainHost;
  line: RackLine;
  work: MacroWork;
  /** いちばん新しい編集で、マクロが失った先。 */
  dropped: readonly DroppedMacroTarget[];
}

/** ラックのマクロ: つまみが 1 段に 4 つずつ並び、下に、開いているものの設定が出る。チェーンをすべてたたんでも、残る。マクロがなければ、何も出さない。 */
export function RackMacros({ host, line, work, dropped, run, grasp }: Props) {
  const views = macroViews(host, line.number, line.rack);
  if (views.length === 0) return null;
  const opened = views.find(({ macro }) => macro.id === work.open);
  const loss = lossText(dropped, line.rack);
  return (
    <div className="rack-macros">
      <div className="macro-knobs">
        {views.map((shown) => (
          <MacroKnob
            key={shown.macro.id}
            host={host}
            shown={shown}
            drift={driftText(host, shown.macro)}
            open={shown === opened}
            work={work}
            run={run}
            grasp={grasp}
          />
        ))}
      </div>
      {opened && <MacroDrawer host={host} rack={line.rack} shown={opened} work={work} run={run} />}
      {loss !== "" && <output className="macro-loss">{loss}</output>}
    </div>
  );
}
