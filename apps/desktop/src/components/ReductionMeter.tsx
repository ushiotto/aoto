import { type MeterFeed, useReduction } from "../hooks/useMeters";
import { reductionBar } from "../logic/meters";
import type { DeviceId } from "../types";

interface Props {
  /** 読み上げの名前の頭 (どのトラックの、どのデバイスか)。 */
  prefix: string;
  device: DeviceId;
  feed: MeterFeed;
}

/** コンプレッサーかリミッターが下げている量。棒は、右の端 (0 dB) から左へ伸びる。 */
export function ReductionMeter({ prefix, device, feed }: Props) {
  const { length, text } = reductionBar(useReduction(feed, device));
  return (
    <figure
      className="reduction"
      aria-label={`${prefix} が下げている量`}
      title="出口の音が、いま下がっている量 (直近 0.1 秒の、いちばん大きなところ)。メイクアップは数えず、Mix で元の音を混ぜれば、そのぶん小さい。棒の左の端が 24 dB"
    >
      <div className="reduction-plot">
        <span className="reduction-bar" style={{ width: `${length}%` }} />
      </div>
      <figcaption>{text}</figcaption>
    </figure>
  );
}
