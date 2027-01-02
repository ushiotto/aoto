import type { MeterFeed } from "../hooks/useMeters";
import { rackCount, stepMaster } from "../logic/mixer";
import { formatDb } from "../logic/trackCommands";
import { Busses, type BussesProps } from "./Busses";
import { LevelMeter } from "./LevelMeter";
import { LoudnessReadout } from "./LoudnessReadout";
import { OpButton } from "./OpButton";
import { HeardStepper } from "./HeardStepper";

interface Props extends BussesProps {
  meters: MeterFeed;
  /** マスターのデバイスチェーンの欄が開いているか。 */
  chained: boolean;
  toggleChain: () => void;
}

/**
 * 音の集まるところ: リターンとグループを足すボタンと、マスター。いちばん上に、すべてのトラックの音作りのつまみをたたむボタン。
 *
 * マスターは、すべてのトラックの和の音量、そのあとのデバイスチェーン、最後の出力の聞こえる大きさとメーター。はじめは何も挿していない (0 dB を超えても止めない)。
 */
export function MasterStrip({ view, meters, fold, chained, run, toggleChain }: Props) {
  const { master } = view.project;
  return (
    <div className="strip master">
      <Busses view={view} fold={fold} run={run} />
      <div className="mixer">
        {/* たたんだときは、名前とチェーンを 1 行に並べる。 */}
        {!fold.folded && <strong>Master</strong>}
        <HeardStepper
          operation="master_volume"
          map={{ type: "master_volume" }}
          name="Vol"
          label="マスターの音量"
          value={master.volume_db}
          show={formatDb}
          warns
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
            title={`${
              chained
                ? "デバイスチェーンを閉じる"
                : "デバイスチェーンを開く (音量のあと。リミッターは、いちばんうしろに)"
            }${rackCount(master.racks)}`}
            onClick={toggleChain}
          >
            FX
          </OpButton>
        </div>
        <LoudnessReadout feed={meters} />
        <div className="param">
          <LevelMeter label="マスターのメーター" feed={meters} source="master" />
        </div>
      </div>
    </div>
  );
}
