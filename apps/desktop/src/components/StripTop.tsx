import type { Action } from "../logic/action";
import { chainOf } from "../logic/chain";
import { hearsInput } from "../logic/clips";
import { paramTarget } from "../logic/mapTargets";
import { rackCount, setMonitor } from "../logic/mixer";
import { MONITORS, MONITOR_NAMES } from "../logic/monitor";
import { INSTRUMENTS, setInstrument } from "../logic/trackCommands";
import type { Track } from "../types";
import { Choice } from "./Choice";
import { OpButton } from "./OpButton";

interface Props {
  track: Track;
  folded: boolean;
  chained: boolean;
  run: (action: Action) => void;
  toggleChain: () => void;
}

/** ストリップのいちばん上の行: 音源か、入力の音を聞くか (オーディオトラック) と、デバイスチェーンの欄を開くボタン。 */
export function StripTop({ track, folded, chained, run, toggleChain }: Props) {
  const { instrument: source } = chainOf(track);
  const instrument = folded ? null : source;
  const hears = hearsInput(track);
  const other = hears ? "Mon" : "Chain";
  return (
    <div className="param">
      <span className="dim">{instrument ? "Src" : other}</span>
      {instrument && (
        <Choice
          label={`${track.name} の音源`}
          value={instrument.instrument}
          map={paramTarget(track, instrument, "instrument")}
          options={INSTRUMENTS}
          onChange={(value) => {
            run(setInstrument(track, instrument, value));
          }}
        />
      )}
      {hears && (
        <Choice
          label={`${track.name} で入力の音を聞く`}
          value={track.strip.monitor}
          options={MONITORS}
          labels={MONITOR_NAMES}
          onChange={(monitor) => {
            run(setMonitor(track, monitor));
          }}
        />
      )}
      <OpButton
        operation="chain_open"
        className="switch"
        aria-label={`${track.name} のデバイスチェーン`}
        aria-pressed={chained}
        title={`デバイスチェーンを${chained ? "閉じる" : "開く"}${rackCount(track.racks)}`}
        onClick={toggleChain}
      >
        FX
      </OpButton>
    </div>
  );
}
