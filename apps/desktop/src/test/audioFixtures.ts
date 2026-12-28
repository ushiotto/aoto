// 音声の状態と報告の見本。
import type { AudioDevice, AudioReport, AudioStatus, AudioStream } from "../types";
import { CALM } from "./transportFixtures";

/** 出力デバイス。44.1 / 48 / 96 kHz、バッファは 64 から 2048 フレーム。 */
export function audioDevice(overrides: Partial<AudioDevice> = {}): AudioDevice {
  return {
    id: "mock:a",
    name: "Speakers",
    is_default: false,
    channels: 2,
    sample_rate: 48_000,
    sample_rates: [44_100, 48_000, 96_000],
    buffer_frames: { min: 64, max: 2048 },
    ...overrides,
  };
}

type Running = Extract<AudioStatus, { state: "running" }>;

/** 開いている音声の流れ。 */
export const stream = (sample_rate = 48_000): AudioStream => ({
  device: "mock:a",
  name: "Speakers",
  follows_default: true,
  sample_rate,
  channels: 2,
  pair: "1/2",
  buffer_frames: 512,
});

/** 音声の状態。既定の出力 (`mock:a`) についていって、48 kHz で動いている。 */
export function audioStatus(overrides: Partial<Running> = {}): AudioStatus {
  return {
    serial: 1,
    state: "running",
    settings: { device: "default", sample_rate: "default", buffer: "default", pair: "1/2" },
    stream: stream(),
    xruns: 0,
    retry: null,
    events: [{ serial: 1, kind: "started" }],
    ...CALM,
    ...overrides,
  };
}

/** デバイスがいなくなって、止まっている状態 (`mock:b` に固定してあった)。 */
export function audioLost(serial = 2): AudioStatus {
  return {
    serial,
    state: "failed",
    reason: "device_lost",
    settings: { device: { id: "mock:b" }, sample_rate: "default", buffer: "default", pair: "1/2" },
    stream: null,
    xruns: 3,
    retry: { attempt: 2, attempts: 6 },
    events: [
      { serial: 1, kind: "started" },
      { serial, kind: "device_lost" },
    ],
    ...CALM,
  };
}

/** 音声の報告: 状態と、デバイスの一覧 (`mock:a` が既定、`mock:b` は 44.1 kHz)。 */
export function audioReport(status: AudioStatus = audioStatus(), devices?: AudioDevice[]): AudioReport {
  return {
    status,
    inputs: [
      { id: "mock:mic", name: "Mic", is_default: true, channels: 1, sample_rate: 48_000 },
      { id: "mock:line", name: "Interface", is_default: false, channels: 4, sample_rate: 44_100 },
    ],
    devices: devices ?? [
      audioDevice({ is_default: true }),
      audioDevice({ id: "mock:b", name: "Interface", sample_rate: 44_100 }),
    ],
  };
}
