import type { MeterFeed } from "../hooks/useMeters";
import type { Action } from "../logic/action";
import { stepMaster } from "../logic/mixer";
import { addGroup, addReturn } from "../logic/routing";
import { formatDb } from "../logic/trackCommands";
import type { View } from "../types";
import { AddButton } from "./AddButton";
import { FoldButton, type Folding } from "./FoldButton";
import { LevelMeter } from "./LevelMeter";
import { OpButton } from "./OpButton";
import { Stepper } from "./Stepper";

interface Props extends Folding {
  view: View;
  meters: MeterFeed;
  /** マスターのデバイスチェーンの欄が開いているか。 */
  chained: boolean;
  run: (action: Action) => void;
  toggleChain: () => void;
}

/**
 * 音の集まるところ: リターンとグループを足すボタンと、マスター。いちばん上に、すべてのトラックの音作りのつまみをたたむボタン。
 *
 * マスターは、すべてのトラックの和の音量、そのあとのデバイスチェーン、最後の出力のメーター。はじめは何も挿していない (0 dB を超えても止めない)。
 */
export function MasterStrip({ view, meters, fold, chained, run, toggleChain }: Props) {
  const { master } = view.project;
  return (
    <div className="strip master">
      <FoldButton fold={fold} />
      <div className="busses">
        <AddButton view={view} operation="return_add" kind="return" label="+ Return" add={addReturn} run={run} />
        <AddButton view={view} operation="group_add" kind="group" label="+ Group" add={addGroup} run={run} />
      </div>
      <div className="mixer">
        {/* たたんだときは、名前とチェーンを 1 行に並べる。 */}
        {!fold.folded && <strong>Master</strong>}
        <Stepper
          operation="master_volume"
          map={{ type: "master_volume" }}
          name="Vol"
          label="マスターの音量"
          value={formatDb(master.volume_db)}
          hot={master.volume_db > 0}
          onStep={(d) => {
            run(stepMaster(d));
          }}
        />
        <div className="param">
          <span className="dim">{fold.folded ? "Master" : "Chain"}</span>
          <OpButton
            operation="chain_open"
            className="switch"
            aria-label="Master のデバイスチェーン"
            aria-pressed={chained}
            title={
              chained
                ? "デバイスチェーンを閉じる"
                : "デバイスチェーンを開く (音量のあと。リミッターは、いちばんうしろに)"
            }
            onClick={toggleChain}
          >
            FX
          </OpButton>
        </div>
        <div className="param">
          <LevelMeter label="マスターのメーター" feed={meters} source="master" />
        </div>
      </div>
    </div>
  );
}
