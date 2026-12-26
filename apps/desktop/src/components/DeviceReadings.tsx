import { type MeterFeed, useKeyWait } from "../hooks/useMeters";
import { latencyText } from "../logic/devices";
import { curveRate } from "../logic/eqCurve";
import type { AudioStatus, Device } from "../types";
import { NoteReading } from "./NoteReading";
import { ReductionMeter } from "./ReductionMeter";

interface Props {
  device: Device;
  /** 読み上げの名前の頭 (どのトラックの、どのデバイスか)。 */
  prefix: string;
  audio: AudioStatus | null;
  meters: MeterFeed;
}

/** デバイスの、動かせない表示: スケールとコードの音、遅れ、いま下げている量。つまみを開いていなくても見える。 */
export function DeviceReadings({ device, prefix, audio, meters }: Props) {
  const latency = latencyText(device.kind, curveRate(audio).rate, useKeyWait(meters, device.id));
  return (
    <>
      <NoteReading device={device} prefix={prefix} />
      {latency !== null && (
        <p
          className="device-note"
          title="このデバイスを通すと、音がこれだけ遅れる (バイパスしても同じ)。鍵待ちは、鍵のトラックの音が着くのを待つぶん"
        >
          {latency}
        </p>
      )}
      {(device.kind === "compressor" || device.kind === "limiter") && (
        <ReductionMeter prefix={prefix} device={device.id} feed={meters} />
      )}
    </>
  );
}
