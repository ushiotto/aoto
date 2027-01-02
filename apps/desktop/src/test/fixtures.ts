// テスト用のプロジェクト。必要なところだけ上書きして使う。
import type { NoteClip } from "../logic/clips";
import { type Chain, chainOf } from "../logic/chain";
import type {
  ClipId,
  Command,
  Device,
  Distortion,
  Filter,
  Instrument,
  Note,
  Pad,
  ParamId,
  Project,
  Recoverable,
  Strip,
  Track,
  View,
} from "../types";
import { SAMPLER, SYNTHS } from "./samplerFixture";
import { padsSent } from "./sentPads";
import { slots, summarize, type Clips } from "./summary";
import { playhead, runtime, transport } from "./transportFixtures";

export { audioDevice, audioLost, audioReport, audioStatus, stream } from "./audioFixtures";
export { commandOf } from "./onlyCommand";
export { FOLLOW, monitoring, playhead, playing, runtime, slotState, transport } from "./transportFixtures";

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
const STRIP: Strip = { volume_db: 0, pan: 0, muted: false, soloed: false, armed: false, monitor: "off", off: false };

/**
 * トラック。チェーンは、新しいトラックと同じ並び (音源、歪み、クラッシャー、フィルター、音量) で、
 * デバイスの ID はトラックの ID の続き。音作りの値は、名前で上書きできる (`track({ gain_db: 3 })`)。
 * チェーンそのものを変えるときは `devices` を渡す。
 */
type TrackParts = Partial<Omit<Track, "clips" | "pads"> & Sound> & {
  clips?: Clips | Track["clips"];
  pads?: Pad[] | Track["pads"];
};
export function track(overrides: TrackParts = {}): Track {
  const { id = 10, name = "Bass", clips = [null, null], devices, strip, ...rest } = overrides;
  const { role = "track", output = null, sends = [], racks, pads, ...values } = rest;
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
    {
      id: id * 100 + 1,
      bypassed: false,
      kind: "instrument",
      instrument: sound.instrument,
      ...SAMPLER,
      ...SYNTHS,
    },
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
  return {
    id,
    name,
    role,
    output,
    sends,
    devices: devices ?? chain,
    strip: strip ?? STRIP,
    clips: slots(clips),
    ...(racks === undefined ? {} : { racks }),
    ...padsSent(pads),
  };
}

/** リターンかグループ (スロットも音源もない)。 */
export const bus = (role: "return" | "group", overrides: TrackParts = {}): Track =>
  track({ id: 20, name: "Room", role, clips: [], devices: [], ...overrides });

/** `track(overrides)` のチェーンの 5 つのデバイス。 */
export function fullChain(overrides: TrackParts = {}): Required<Chain> {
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

/** 画面に届いた形のプロジェクト。中身を持っているのは、`opened` のクリップ (書かなければ、はじめのクリップ) だけ。 */
export function project({ tracks, ...overrides }: Partial<Project> = {}, opened?: ClipId | null): Project {
  const whole: Project = {
    tempo: 120,
    transport: transport(),
    launch: { quantize: "bar", empty_slots: "stop" },
    master: { volume_db: 0, devices: [] },
    tracks: tracks ?? [
      track({ clips: [clip({ name: "Riff" }), null] }),
      track({ id: 11, name: "Drums", instrument: "kick" }),
    ],
    scenes: [
      { id: 1, name: "Intro" },
      { id: 2, name: "Drop" },
    ],
    ...overrides,
  };
  return summarize(whole, opened);
}

/** シーンの順に、`filled` の ID のシーンだけにクリップがある。 */
export const clipsIn = (scenes: Project["scenes"], filled: readonly number[]) =>
  scenes.map(({ id }) => (filled.includes(id) ? clip({ id: 100 + id }) : null));

/** `count` 個のシーン。ID は、1 からの番号と同じ。 */
export const scenesOf = (count: number): Project["scenes"] =>
  Array.from({ length: count }, (_, index) => ({ id: index + 1, name: "" }));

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
