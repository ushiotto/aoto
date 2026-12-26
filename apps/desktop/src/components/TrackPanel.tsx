import type { AssetActions } from "../hooks/useAssets";
import { type MeterFeed, useMeter } from "../hooks/useMeters";
import type { Grasp } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { keyArea } from "../logic/keyFocus";
import type { PanelFace } from "../logic/session";
import type { AudioStatus, Track, View } from "../types";
import { ChainFace } from "./ChainFace";
import { OpButton } from "./OpButton";
import { RoutingFace } from "./RoutingFace";

interface Props {
  view: View;
  track: Track;
  face: PanelFace;
  audio: AudioStatus | null;
  assets: AssetActions;
  meters: MeterFeed;
  run: (action: Action) => void;
  grasp: Grasp;
  /** 面を替える (null なら、欄を閉じる)。 */
  show: (face: PanelFace | null) => void;
}

const FACES = [
  { face: "devices", mark: "FX", name: "デバイスチェーン", operation: "chain_open" },
  { face: "routing", mark: "I/O", name: "行き先", operation: "routing_open" },
] as const;

/**
 * トラック 1 本の欄。デバイスチェーンか、音の行き先 (出力とセンド) の、どちらかの面を見せる。
 * 画面の右に置く: 窓が低いとき、下にはピアノロールと分け合う高さが残らない。
 */
export function TrackPanel({ view, track, face, audio, assets, meters, run, grasp, show }: Props) {
  return (
    <section className="chain" aria-label={FACES.find((one) => one.face === face)?.name} {...keyArea("chain")}>
      <div className="chain-head">
        <strong className="fit" title={track.name}>
          {track.name}
        </strong>
        <OverCount track={track} meters={meters} />
        {FACES.map(({ face: other, mark, name, operation }) => (
          <OpButton
            key={other}
            operation={operation}
            className="face"
            aria-label={`${name}の面`}
            aria-pressed={other === face}
            title={`${name}を見せる`}
            onClick={() => {
              show(other);
            }}
          >
            {mark}
          </OpButton>
        ))}
        <OpButton
          operation="chain_close"
          aria-label="トラックの欄を閉じる"
          title="トラックの欄を閉じる"
          onClick={() => {
            show(null);
          }}
        >
          ×
        </OpButton>
      </div>
      {face === "devices" ? (
        <ChainFace view={view} track={track} audio={audio} meters={meters} assets={assets} run={run} grasp={grasp} />
      ) : (
        <RoutingFace view={view} track={track} run={run} grasp={grasp} />
      )}
    </section>
  );
}

/** このトラックの音の、0 dB を超えたサンプルの数 (直近 0.4 秒)。止めはしないので、数で知らせる。 */
function OverCount({ track, meters }: Pick<Props, "track" | "meters">) {
  const { samplesOver } = useMeter(meters, track.id);
  return (
    <span
      className={`over-count${samplesOver > 0 ? " hot" : ""}`}
      title="トラックの出力 (音量のあと) で、0 dB を超えたサンプルの数。直近 0.4 秒。音は止めない"
    >
      0 dB 超え {samplesOver}
    </span>
  );
}
