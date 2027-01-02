import type { Action } from "../logic/action";
import { LFO_NAMES, type LfoAt } from "../logic/lfo";
import { byNoteRefusal, setStart, START_NAMES, startOf, STARTS } from "../logic/lfoStart";
import type { LineHost } from "../logic/lineHost";
import type { Lfo, Project } from "../types";
import { LfoDial } from "./LfoDial";

interface Props {
  project: Project;
  track: LineHost;
  lfo: Lfo;
  at: LfoAt;
  label: string;
  run: (action: Action) => void;
}

/** 周のどこから始めるかと、その周をトラックで 1 つ数えるか、ノート 1 つずつの頭から数えるか。マスターにはノートがないので、後のほうは出さない。 */
export function LfoStart({ project, track, lfo, at, label, run }: Props) {
  const refusal = byNoteRefusal(project, track, lfo);
  return (
    <>
      <LfoDial
        at={{ ...at, part: "phase" }}
        label={`${label}の${LFO_NAMES.phase}`}
        caption={LFO_NAMES.phase}
        value={lfo.phase}
        run={run}
      />
      {track.id !== "master" && (
        <select
          className="lfo-start"
          aria-label={`${label}の揺れ方`}
          value={startOf(lfo)}
          disabled={refusal !== null}
          title={refusal ?? "トラックで 1 つ: どの音も同じに揺れる。ノートごと: 音 1 つずつの頭から揺れ始める"}
          onChange={({ target: { value } }) => {
            const start = STARTS.find((own) => own === value);
            if (start !== undefined) run(setStart(at, start));
          }}
        >
          {STARTS.map((own) => (
            <option key={own} value={own}>
              {START_NAMES[own]}
            </option>
          ))}
        </select>
      )}
    </>
  );
}
