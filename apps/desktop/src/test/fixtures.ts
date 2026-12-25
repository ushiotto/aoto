// テスト用のプロジェクト。必要なところだけ上書きして使う。
import { type Chain, chainOf } from "../logic/chain";
import type {
  Clip,
  Command,
  Device,
  DeviceKind,
  Distortion,
  Filter,
  Instrument,
  Note,
  ParamId,
  Project,
  Track,
  View,
} from "../types";

export function note(overrides: Partial<Note> = {}): Note {
  return { id: 100, pitch: 48, start: 1, length: 0.25, velocity: 100, ...overrides };
}

export function clip(overrides: Partial<Clip> = {}): Clip {
  return { id: 50, name: "Clip 1", length_beats: 4, notes: [], ...overrides };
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

/**
 * トラック。チェーンは、新しいトラックと同じ並び (音源、歪み、クラッシャー、フィルター、音量) で、
 * デバイスの ID はトラックの ID の続き。音作りの値は、名前で上書きできる (`track({ gain_db: 3 })`)。
 * チェーンそのものを変えるときは `devices` を渡す。
 */
export function track(overrides: Partial<Track & Sound> = {}): Track {
  const { id = 10, name = "Bass", clips = [null, null], devices, ...values } = overrides;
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
    { id: id * 100 + 1, bypassed: false, kind: "instrument", instrument: sound.instrument },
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
  return { id, name, devices: devices ?? chain, clips };
}

/** `track(overrides)` のチェーンの 5 つのデバイス。 */
export function fullChain(overrides: Partial<Track & Sound> = {}): Required<Chain> {
  const { instrument, drive, crush, filter, gain } = chainOf(track(overrides));
  if (!instrument || !drive || !crush || !filter || !gain) throw new Error("a new track has all five devices");
  return { instrument, drive, crush, filter, gain };
}

/** `track(sound)` のチェーンのデバイスを、種類の名前で。 */
export function devicesOf(sound: Partial<Sound> = {}): Record<DeviceKind, Device> {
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
    runtime: { revision: 0, playing: [] },
    path: null,
    dirty: false,
    protection: { state: "protected" },
    ...overrides,
  };
}

/** `track` (ID) が `clip` (ID) を鳴らしている再生の状態。 */
export function playing(trackId: number, clipId: number): View["runtime"] {
  return { revision: 1, playing: [{ track: trackId, clip: clipId }] };
}
