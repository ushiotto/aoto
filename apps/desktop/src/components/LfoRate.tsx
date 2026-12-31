import { useBound } from "../hooks/useBound";
import { useLanding } from "../hooks/useLanding";
import type { Action } from "../logic/action";
import { LFO_NAMES, setRate, type LfoAt } from "../logic/lfo";
import { namedRate, rateChoices, rateIn, rateText, sameRate, typedRate, type RateUnit } from "../logic/lfoRate";
import type { LfoRate as Rate, Project } from "../types";
import { EditInput } from "./TextFields";
import { signatureAtStart, tempoAtStart } from "../logic/timed";

interface Props {
  at: LfoAt;
  label: string;
  rate: Rate;
  project: Project;
  run: (action: Action) => void;
}

const UNITS = { beats: "拍", hz: "Hz" } as const;

/** 1 周の長さ。名前のある長さを選ぶか、拍か Hz で打ち込む。名前のない長さは、いまの値として一覧の頭に出る。 */
export function LfoRate({ at, label, rate, project, run }: Props) {
  const tempo = tempoAtStart(project);
  const signature = signatureAtStart(project);
  const { root, land } = useLanding<HTMLSelectElement, null>((select) => select);
  // 打ち込みは、はじめたときの速さに対してだけのもの。
  const [typing, setTyping] = useBound<{ unit: RateUnit; from: Rate }>((held) =>
    sameRate(held.from, rate) ? held : null,
  );
  if (typing !== null) {
    const { unit } = typing;
    const leave = () => {
      setTyping(null);
    };
    const end = () => {
      leave();
      land(null);
    };
    return (
      <span className="lfo-typing">
        <EditInput
          className="lfo-rate-input"
          label={`${label}の${LFO_NAMES.rate} (${UNITS[unit]})`}
          text={rateIn(unit, rate, tempo)}
          proposed={!(unit in rate)}
          onCancel={end}
          onLeave={leave}
          onCommit={(typed) => {
            end();
            const next = typedRate(unit, typed);
            if (next !== null && !sameRate(next, rate)) run(setRate(at, next));
          }}
        />
        <span className="dim">{UNITS[unit]}</span>
      </span>
    );
  }
  const named = namedRate(rate, signature);
  const choices = rateChoices(signature);
  return (
    <select
      ref={root}
      className="route-target lfo-rate"
      aria-label={`${label}の${LFO_NAMES.rate}`}
      title="1 周の長さ。T は三連、D は付点"
      value={named?.name ?? ""}
      onChange={({ target: { value } }) => {
        const choice = choices.find(({ name }) => name === value);
        if (choice !== undefined) run(setRate(at, { beats: choice.beats }));
        else if (value === "beats" || value === "hz") setTyping({ unit: value, from: rate });
      }}
    >
      {named === null && <option value="">{rateText(rate, signature)}</option>}
      {choices.map(({ name }) => (
        <option key={name} value={name}>
          {name}
        </option>
      ))}
      <option value="beats">拍で…</option>
      <option value="hz">Hz で…</option>
    </select>
  );
}
