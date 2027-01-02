import type { Action } from "../logic/action";
import type { LfoMap } from "../hooks/useLfoMap";
import { LFO_NAMES, addTarget, addTargetRefusal, clearTarget, partMark, partName, type LfoAt } from "../logic/lfo";
import { chipsOf, targetGroups } from "../logic/lfoTargets";
import { byNote, noneByNote } from "../logic/lfoStart";
import type { LineHost } from "../logic/lineHost";
import type { Lfo, Project } from "../types";
import { LfoDial } from "./LfoDial";
import { OpButton } from "./OpButton";

interface Props {
  project: Project;
  track: LineHost;
  lfo: Lfo;
  label: string;
  map: LfoMap;
  run: (action: Action) => void;
  /** もう動かしている先の札へ、フォーカスを移す。 */
  reveal: (key: string) => void;
}

/** LFO 1 つが動かす先: 札 (量のつまみと、外すボタン) と、一覧から足す欄。 */
export function LfoTargets({ project, track, lfo, label, map, run, reveal }: Props) {
  const at: LfoAt = { track: track.id, lfo: lfo.id };
  const full = addTargetRefusal(lfo) ?? (byNote(lfo) ? noneByNote(project, track) : null);
  const groups = targetGroups(project, track, lfo);
  return (
    <>
      {lfo.targets.length > 0 && (
        <ul className="lfo-targets" aria-label={`${label}の先`}>
          {chipsOf(project, track, lfo).map(({ key, target, name, depth, idle }) => (
            <li key={key} className="lfo-target" {...partMark(partName(lfo.id, key))}>
              <LfoDial
                at={{ ...at, part: "depth", target }}
                label={`${label}が ${name} を動かす${LFO_NAMES.depth}`}
                caption={name}
                value={depth}
                idle={idle}
                run={run}
              />
              <OpButton
                operation="lfo_unmap"
                aria-label={`${label}から ${name} を外す`}
                title="先を外す (Undo で戻せる)"
                onClick={() => {
                  run(clearTarget(at, target));
                }}
              >
                ×
              </OpButton>
            </li>
          ))}
        </ul>
      )}
      <div className="lfo-line" {...partMark(partName(lfo.id, ""))}>
        <OpButton
          operation="lfo_map"
          aria-label={`${label}の先を、つまみを押して選ぶ`}
          disabled={full !== null}
          title={full ?? `押してから、${track.id === "master" ? "マスター" : "このトラック"}のつまみを押す`}
          onClick={() => {
            map.start(lfo.id);
          }}
        >
          Map
        </OpButton>
        <select
          className="route-target lfo-pick"
          aria-label={`${label}の先を選ぶ`}
          value=""
          disabled={full !== null}
          title={full ?? "つまみを押す代わりに、一覧から選ぶ (● は、もう動かしている)"}
          onChange={({ target: { value } }) => {
            const option = groups.flatMap(({ options }) => options).find(({ key }) => key === value);
            if (option?.moved === true) reveal(option.key);
            else if (option !== undefined) run(addTarget(at, option.target));
          }}
        >
          <option value="">{full ?? "＋ 先を選ぶ"}</option>
          {groups.map((group) => (
            <optgroup key={group.options[0]?.key} label={group.label}>
              {group.options.map((option) => (
                <option key={option.key} value={option.key}>
                  {option.moved ? "● " : ""}
                  {option.label}
                </option>
              ))}
            </optgroup>
          ))}
        </select>
      </div>
    </>
  );
}
