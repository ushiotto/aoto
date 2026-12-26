// テスト用のプロジェクト。必要なところだけ上書きして使う。
import type { NoteClip } from "../logic/clips";
import { type Chain, chainOf } from "../logic/chain";
import type {
  AudioDevice,
  AudioReport,
  AudioStatus,
  AudioStream,
  Command,
  Device,
  Distortion,
  Filter,
  Instrument,
  Note,
  ParamId,
  Project,
  Recoverable,
  Strip,
  Track,
  View,
} from "../types";
import { SAMPLER } from "./samplerFixture";
import { playhead, runtime, transport } from "./transportFixtures";

export { commandOf } from "./onlyCommand";
export { FOLLOW, playhead, playing, runtime, slotState, transport } from "./transportFixtures";

export function note(overrides: Partial<Note> = {}): Note {
  return { id: 100, pitch: 48, start: 1, length: 0.25, velocity: 100, ...overrides };
}

export function clip(overrides: Partial<NoteClip> = {}): NoteClip {
  return {
    id: 50,
    name: "Clip 1",
    length_beats: 4,
    launch: { mode: "trigger", quantize: null },
    notes: [],
    ...overrides,
  };
}

/** トラックの音作りの値 (新しいトラックのチェーンの、5 つのデバイスの設定値)。 */
export interface Sound {
  instrument: Instrument;
  drive_db: number;
  distortion: Distortion;
  crush_bits: number;
  crush_rate_hz: number;
  filter: Filter;
  cutoff_hz: number;
  resonance: number;
  gain_db: number;
}

/** 新しいトラックのストリップ。 */
const STRIP: Strip = { volume_db: 0, pan: 0, muted: false, soloed: false, armed: false, monitor: "off" };

/**
 * トラック。チェーンは、新しいトラックと同じ並び (音源、歪み、クラッシャー、フィルター、音量) で、
 * デバイスの ID はトラックの ID の続き。音作りの値は、名前で上書きできる (`track({ gain_db: 3 })`)。
 * チェーンそのものを変えるときは `devices` を渡す。
 */
export function track(overrides: Partial<Track & Sound> = {}): Track {
  const { id = 10, name = "Bass", clips = [null, null], devices, strip, ...rest } = overrides;
  const { role = "track", output = null, sends = [], ...values } = rest;
  const sound: Sound = {
    instrument: "saw",
    drive_db: 0,
    distortion: "fold",
    crush_bits: 0,
    crush_rate_hz: 0,
    filter: "off",
    cutoff_hz: 1000,
    resonance: 0.5,
    gain_db: 0,
    ...values,
  };
  const chain: Device[] = [
    { id: id * 100 + 1, bypassed: false, kind: "instrument", instrument: sound.instrument, ...SAMPLER },
    { id: id * 100 + 2, bypassed: false, kind: "drive", drive_db: sound.drive_db, distortion: sound.distortion },
    {
      id: id * 100 + 3,
      bypassed: false,
      kind: "crush",
      crush_bits: sound.crush_bits,
      crush_rate_hz: sound.crush_rate_hz,
    },
    {
      id: id * 100 + 4,
      bypassed: false,
      kind: "filter",
      filter: sound.filter,
      cutoff_hz: sound.cutoff_hz,
      resonance: sound.resonance,
    },
    { id: id * 100 + 5, bypassed: false, kind: "gain", gain_db: sound.gain_db },
  ];
  return { id, name, role, output, sends, devices: devices ?? chain, strip: strip ?? STRIP, clips };
}

/** リターンかグループ (スロットも音源もない)。 */
export const bus = (role: "return" | "group", overrides: Partial<Track> = {}): Track =>
  track({ id: 20, name: "Room", role, clips: [], devices: [], ...overrides });

/** `track(overrides)` のチェーンの 5 つのデバイス。 */
export function fullChain(overrides: Partial<Track & Sound> = {}): Required<Chain> {
  const { instrument, drive, crush, filter, gain } = chainOf(track(overrides));
  if (!instrument || !drive || !crush || !filter || !gain) throw new Error("a new track has all five devices");
  return { instrument, drive, crush, filter, gain };
}

/** `track(sound)` のチェーンのデバイスを、種類の名前で。 */
export function devicesOf(sound: Partial<Sound> = {}): Record<keyof Chain, Device> {
  const [instrument, drive, crush, filter, gain] = track(sound).devices;
  if (!instrument || !drive || !crush || !filter || !gain) throw new Error("a new track has all five devices");
  return { instrument, drive, crush, filter, gain };
}

/** 数のパラメータを書き換えるコマンドの、パラメータと値。そうでなければ失敗する。 */
export function numberSent(command: Command | null): { param: ParamId; value: number } {
  if (command?.type !== "device_set_param" || typeof command.value !== "number") {
    throw new Error(`not a number parameter: ${JSON.stringify(command)}`);
  }
  return { param: command.param, value: command.value };
}

export function project(overrides: Partial<Project> = {}): Project {
  return {
    tempo: 120,
    transport: transport(),
    launch: { quantize: "bar", empty_slots: "stop" },
    master: { volume_db: 0, devices: [] },
    tracks: [track({ clips: [clip({ name: "Riff" }), null] }), track({ id: 11, name: "Drums", instrument: "kick" })],
    scenes: [
      { id: 1, name: "Intro" },
      { id: 2, name: "Drop" },
    ],
    ...overrides,
  };
}

export function view(overrides: Partial<View> = {}): View {
  return {
    document: "00000000000000a1.0",
    sequence: "0",
    project: project(),
    revision: 0,
    runtime: runtime(),
    playhead: playhead(),
    path: null,
    dirty: false,
    protection: { state: "protected" },
    ...overrides,
  };
}

/** 前の起動が残した、保存していない作業。 */
export function recoverable(overrides: Partial<Recoverable> = {}): Recoverable {
  return { journal: "00000000000000b1.0", path: "/music/song.aoto", current: false, bytes: 100, ...overrides };
}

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

/** 入力の音を、聞くよう頼まれていない。 */
export const NOT_HEARD: Monitoring = { state: "off", latency_ms: null, underruns: 0, overruns: 0 };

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
    warnings: [],
    monitoring: NOT_HEARD,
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
    warnings: [],
    monitoring: NOT_HEARD,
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
