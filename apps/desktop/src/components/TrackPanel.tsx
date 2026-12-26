import type { AssetActions } from "../hooks/useAssets";
import { type MeterFeed, useMeter } from "../hooks/useMeters";
import type { Grasp } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import type { ChainHost } from "../logic/host";
import { keyArea } from "../logic/keyFocus";
import type { AudioStatus, View } from "../types";
import { ChainFace } from "./ChainFace";
import { OpButton } from "./OpButton";
import { RoutingFace } from "./RoutingFace";

interface Props {
  view: View;
  host: ChainHost;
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
type PanelFace = (typeof FACES)[number]["face"];

/**
 * トラック 1 本か、マスターの欄。デバイスチェーンか、音の行き先 (出力とセンド) の、どちらかの面を見せる。マスターの先は出力だけなので、
 * 行き先の面はない。
 * 画面の右に置く: 窓が低いとき、下にはピアノロールと分け合う高さが残らない。
 */
export function TrackPanel({ view, host, face: chosen, audio, assets, meters, run, grasp, show }: Props) {
  const track = view.project.tracks.find(({ id }) => id === host.id);
  const face = track ? chosen : "devices";
  const faces = track ? FACES : [];
  const close = `${track ? "トラック" : "マスター"}の欄を閉じる`;
  return (
    <section className="chain" aria-label={FACES.find((one) => one.face === face)?.name} {...keyArea("chain")}>
      <div className="chain-head">
        <strong className="fit" title={host.name}>
          {host.name}
        </strong>
        <OverCount host={host} meters={meters} />
        {faces.map(({ face: other, mark, name, operation }) => (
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
          aria-label={close}
          title={close}
          onClick={() => {
            show(null);
          }}
        >
          ×
        </OpButton>
      </div>
      {face === "devices" || !track ? (
        <ChainFace view={view} host={host} audio={audio} meters={meters} assets={assets} run={run} grasp={grasp} />
      ) : (
        <RoutingFace view={view} track={track} run={run} grasp={grasp} />
      )}
    </section>
  );
}

const OUTPUTS = {
  track: "トラックの出力 (音量のあと) ",
  master: "マスターの出力 (デバイスのあと。メトロノームは入らない) ",
} as const;

/** このトラック (かマスター) の音の、0 dB を超えたサンプルの数 (直近 0.4 秒)。止めはしないので、数で知らせる。 */
function OverCount({ host, meters }: Pick<Props, "host" | "meters">) {
  const { samplesOver } = useMeter(meters, host.id);
  return (
    <span
      className={`over-count${samplesOver > 0 ? " hot" : ""}`}
      title={`${OUTPUTS[host.id === "master" ? "master" : "track"]}で、0 dB を超えたサンプルの数。直近 0.4 秒。音は止めない`}
    >
      0 dB 超え {samplesOver}
    </span>
  );
}
