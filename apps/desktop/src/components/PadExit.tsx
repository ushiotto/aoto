import type { Action } from "../logic/action";
import { exitPick, setPadChain } from "../logic/padExits";
import type { Pad, Track } from "../types";

interface Props {
  track: Track;
  pad: Pad;
  /** 読み上げの名前の頭 (どのパッドか)。 */
  name: string;
  run: (action: Action) => void;
}

/** パッドの出口: 音源のすぐうしろのラックの、どのチェーンに出るか。選べるものがなければ、何も出さない。 */
export function PadExit({ track, pad, name, run }: Props) {
  const pick = exitPick(track, pad);
  if (pick === null) return null;
  const { chosen, choices, told } = pick;
  return (
    <div className="pad-exit">
      <span className="dim">出口</span>
      <select
        className="route-target pad-exit-pick"
        aria-label={`${name} の出口`}
        title="このパッドの音が入る、ラックのチェーン"
        value={chosen?.chain ?? ""}
        onChange={(e) => {
          const next = choices.find(({ chain }) => String(chain) === e.target.value);
          run(setPadChain(track, pad, next?.chain ?? null));
        }}
      >
        <option value="">名指しなし</option>
        {choices.map(({ chain, name: text, resting }) => (
          <option key={chain} value={chain}>
            {resting ? `${text} (休み)` : text}
          </option>
        ))}
      </select>
      <span className="dim">{told}</span>
    </div>
  );
}
