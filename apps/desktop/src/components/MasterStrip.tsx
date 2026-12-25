import type { MeterFeed } from "../hooks/useMeters";
import type { Action } from "../logic/action";
import { stepMaster } from "../logic/mixer";
import { formatDb } from "../logic/trackCommands";
import type { Master } from "../types";
import { LevelMeter } from "./LevelMeter";
import { Stepper } from "./Stepper";

interface Props {
  master: Master;
  meters: MeterFeed;
  run: (action: Action) => void;
}

/** マスター: すべてのトラックの和の音量と、最後の出力のメーター。リミッターは入れていない (0 dB を超えても止めない)。 */
export function MasterStrip({ master, meters, run }: Props) {
  return (
    <div className="strip master">
      <span className="dim">Limiter OFF</span>
      <div className="mixer">
        <strong>Master</strong>
        <Stepper
          operation="master_volume"
          name="Vol"
          label="マスターの音量"
          value={formatDb(master.volume_db)}
          hot={master.volume_db > 0}
          onStep={(d) => {
            run(stepMaster(d));
          }}
        />
        <div className="param">
          <LevelMeter label="マスターのメーター" feed={meters} source="master" />
        </div>
      </div>
    </div>
  );
}
