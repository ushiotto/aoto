import type { MeterFeed } from "../hooks/useMeters";
import type { Action } from "../logic/action";
import { stepMaster } from "../logic/mixer";
import { tooltipOf } from "../logic/keyHelp";
import { addGroup, addReturn } from "../logic/routing";
import { formatDb } from "../logic/trackCommands";
import type { Master } from "../types";
import { LevelMeter } from "./LevelMeter";
import { OpButton } from "./OpButton";
import { Stepper } from "./Stepper";

interface Props {
  master: Master;
  meters: MeterFeed;
  run: (action: Action) => void;
}

/**
 * 音の集まるところ: リターンとグループを足すボタンと、マスター。
 *
 * マスターは、 すべてのトラックの和の音量と、最後の出力のメーター。リミッターは入れていない (0 dB を超えても止めない)。
 */
export function MasterStrip({ master, meters, run }: Props) {
  return (
    <div className="strip master">
      <div className="busses">
        <OpButton
          operation="return_add"
          title={tooltipOf("return_add")}
          onClick={() => {
            run(addReturn);
          }}
        >
          + Return
        </OpButton>
        <OpButton
          operation="group_add"
          title={tooltipOf("group_add")}
          onClick={() => {
            run(addGroup);
          }}
        >
          + Group
        </OpButton>
      </div>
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
