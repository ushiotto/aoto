import { chainOf } from "../logic/chain";
import { paramTarget } from "../logic/mapTargets";
import { INSTRUMENTS, setInstrument } from "../logic/trackCommands";
import type { MeterFeed } from "../hooks/useMeters";
import type { Track } from "../types";
import { Choice } from "./Choice";
import { DeviceSteppers } from "./DeviceSteppers";
import { OpButton } from "./OpButton";
import { TrackMixer } from "./TrackMixer";
import type { Action } from "../logic/action";

interface Props {
  track: Track;
  meters: MeterFeed;
  /** 音作りのつまみを、たたんでいるか。デバイスチェーンの欄を開くボタンと、ミキサーは残る。 */
  folded: boolean;
  /** このトラックのデバイスチェーンの欄が開いているか。 */
  chained: boolean;
  run: (action: Action) => void;
  toggleChain: () => void;
}

/**
 * トラックの音作り (音源、Gain、歪み、ビットクラッシャー、フィルター) と、その下にミキサー。
 * それぞれ、チェーンの中で最初のその種類のデバイスを動かす。その種類のデバイスがなければ、その項目は出ない。
 */
export function TrackStrip({ track, meters, folded, chained, run, toggleChain }: Props) {
  const chain = chainOf(track);
  const instrument = folded ? null : chain.instrument;
  return (
    <div className={`strip ${track.role}`}>
      <div className="param">
        <span className="dim">{instrument ? "Src" : "Chain"}</span>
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
        <OpButton
          operation="chain_open"
          className="switch"
          aria-label={`${track.name} のデバイスチェーン`}
          aria-pressed={chained}
          title={chained ? "デバイスチェーンを閉じる" : "デバイスチェーンを開く"}
          onClick={toggleChain}
        >
          FX
        </OpButton>
      </div>
      {!folded && <DeviceSteppers track={track} chain={chain} run={run} />}
      <TrackMixer track={track} meters={meters} run={run} />
    </div>
  );
}
