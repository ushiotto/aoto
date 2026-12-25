import type { MeterFeed } from "../hooks/useMeters";
import { latencyText } from "../logic/devices";
import { curveRate } from "../logic/eqCurve";
import type { AudioStatus, Device } from "../types";
import { ReductionMeter } from "./ReductionMeter";

interface Props {
  device: Device;
  /** 読み上げの名前の頭 (どのトラックの、どのデバイスか)。 */
  prefix: string;
  audio: AudioStatus | null;
  meters: MeterFeed;
}

/** デバイスの、動かせない数値: 遅れと、いま下げている量。つまみを開いていなくても見える。 */
export function DeviceReadings({ device, prefix, audio, meters }: Props) {
  const latency = latencyText(device.kind, curveRate(audio).rate);
  return (
    <>
      {latency !== null && (
        <p className="device-note" title="このデバイスを通すと、音がこれだけ遅れる (バイパスしても同じ)">
          {latency}
        </p>
      )}
      {(device.kind === "compressor" || device.kind === "limiter") && (
        <ReductionMeter prefix={prefix} device={device.id} feed={meters} />
      )}
    </>
  );
}
