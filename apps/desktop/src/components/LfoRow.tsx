import type { LfoMap } from "../hooks/useLfoMap";
import type { Action } from "../logic/action";
import {
  LFO_NAMES,
  loopNote,
  partMark,
  partName,
  removeLfo,
  setSeed,
  setShape,
  SHAPE_NAMES,
  SHAPES,
  type LfoAt,
  type LfoHost,
} from "../logic/lfo";
import type { Lfo, LfoId, Project } from "../types";
import { Choice } from "./Choice";
import { LfoDial } from "./LfoDial";
import { LfoRate } from "./LfoRate";
import { LfoTargets } from "./LfoTargets";
import { OpButton } from "./OpButton";
import { ValueInput } from "./TextFields";

interface Props {
  project: Project;
  track: LfoHost;
  lfo: Lfo;
  number: number;
  map: LfoMap;
  run: (action: Action) => void;
  reveal: (lfo: LfoId, key: string) => void;
}

/** LFO 1 つ: 形、速さ、始まり、(サンプル & ホールドなら) 種、先。 */
export function LfoRow({ project, track, lfo, number, map, run, reveal }: Props) {
  const at: LfoAt = { track: track.id, lfo: lfo.id };
  const label = `LFO ${number} `;
  const loop = loopNote(lfo, project.transport);
  return (
    <li className="lfo" {...partMark(partName(lfo.id))}>
      <div className="lfo-line">
        <strong>{number}</strong>
        <Choice
          label={`${label}の形`}
          value={lfo.shape}
          options={SHAPES}
          labels={SHAPE_NAMES}
          onChange={(shape) => {
            run(setShape(at, shape));
          }}
        />
        <LfoRate at={at} label={label} rate={lfo.rate} project={project} run={run} />
        <OpButton
          operation="lfo_remove"
          aria-label={`${label}を消す`}
          title="LFO を消す (Undo で戻せる)"
          onClick={() => {
            run(removeLfo(at));
          }}
        >
          ×
        </OpButton>
      </div>
      <div className="lfo-line">
        <LfoDial
          at={{ ...at, part: "phase" }}
          label={`${label}の${LFO_NAMES.phase}`}
          caption={LFO_NAMES.phase}
          value={lfo.phase}
          run={run}
        />
        {lfo.shape === "sample_hold" && (
          <span className="lfo-seed">
            <span className="dim">種</span>
            <ValueInput
              label={`${label}の種`}
              value={String(lfo.seed)}
              on={`${lfo.id}/${lfo.seed}`}
              read={(typed) => {
                const alone = setSeed(at, typed);
                return (
                  alone &&
                  ((ends) => {
                    run({ alone, ...ends });
                  })
                );
              }}
            />
          </span>
        )}
      </div>
      {lfo.targets.length === 0 && <p className="lfo-note">まだ何も動かしていない</p>}
      {loop !== null && <p className="lfo-note">{loop}</p>}
      <LfoTargets
        project={project}
        track={track}
        lfo={lfo}
        label={label}
        map={map}
        run={run}
        reveal={(key) => {
          reveal(lfo.id, key);
        }}
      />
    </li>
  );
}
