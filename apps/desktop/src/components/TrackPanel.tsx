import type { ComponentProps } from "react";
import { BounceButton } from "./BounceButton";
import { type MeterFeed, useMeter } from "../hooks/useMeters";
import type { Track, View } from "../types";
import type { ChainHost } from "../logic/host";
import { keyArea } from "../logic/keyFocus";
import { DevicesFace } from "./DevicesFace";
import { OpButton } from "./OpButton";
import { RoutingFace } from "./RoutingFace";

interface Props extends ComponentProps<typeof DevicesFace> {
  face: PanelFace;
  /** 面を替える (null なら、欄を閉じる)。 */
  show: (face: PanelFace | null) => void;
  /** トラックをバウンスするダイアログを開く。 */
  bounce: (track: Track, seen: View) => void;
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
export function TrackPanel({ face: chosen, show, bounce, ...devices }: Props) {
  const { view, host, meters, run, grasp } = devices;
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
        <DevicesFace {...devices} />
      ) : (
        <>
          <RoutingFace view={view} track={track} run={run} grasp={grasp} />
          <BounceButton
            track={track}
            bounce={() => {
              bounce(track, view);
            }}
          />
        </>
      )}
    </section>
  );
}

const OUTPUTS = {
  track: "トラックの出力 (音量のあと) ",
  master: "マスターの出力 (デバイスのあと。メトロノームは入らない) ",
} as const;

/** このトラック (かマスター) の音の、0 dB を超えたサンプルの数 (直近 0.4 秒)。止めはしないので、数で知らせる。 */
function OverCount({ host, meters }: { host: ChainHost; meters: MeterFeed }) {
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
