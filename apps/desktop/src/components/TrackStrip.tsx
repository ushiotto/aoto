import { chainOf } from "../logic/chain";
import type { MeterFeed } from "../hooks/useMeters";
import type { Track } from "../types";
import { DeviceSteppers } from "./DeviceSteppers";
import { StripTop } from "./StripTop";
import { TrackMixer } from "./TrackMixer";
import type { Action } from "../logic/action";

interface Props {
  track: Track;
  meters: MeterFeed;
  /** 外側のグループがオフなら、その名前。 */
  offBy: string | null;
  /** 音作りのつまみを、たたんでいるか。デバイスチェーンの欄を開くボタンと、ミキサーは残る。 */
  folded: boolean;
  /** このトラックのデバイスチェーンの欄が開いているか。 */
  chained: boolean;
  run: (action: Action) => void;
  toggleChain: () => void;
}

/**
 * トラックの音作り (いちばん上の行、音源、Gain、歪み、ビットクラッシャー、フィルター) と、その下にミキサー。
 * それぞれ、チェーンの中で最初のその種類のデバイスを動かす。その種類のデバイスがなければ、その項目は出ない。
 */
export function TrackStrip({ track, meters, offBy, folded, chained, run, toggleChain }: Props) {
  const chain = chainOf(track);
  return (
    <div className={`strip ${track.role}`}>
      <StripTop track={track} folded={folded} chained={chained} run={run} toggleChain={toggleChain} />
      {!folded && <DeviceSteppers track={track} chain={chain} run={run} />}
      <TrackMixer track={track} meters={meters} offBy={offBy} run={run} />
    </div>
  );
}
