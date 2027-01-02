// トラック・シーン・テンポを画面から動かすときの Command と、値の表示。DOM に依存しない。
import type { DeviceKind, Distortion, Filter, Instrument, ParamValue, Project, Scene, Track } from "../types";
import { CHOICES } from "../parameters";
import type { Intent, ScreenCommand } from "./action";
import type { Placed } from "./chain";
import type { FreeParam } from "./sampler";
import { formatHz, stepBits, stepCutoff, stepRate, stepResonance } from "./sound";
import type { Stepped } from "./stepped";
import { tempoAtStart } from "./timed";

/** トラックを ID で指す (`id:7`)。並びが変わっても、同じトラックを指し続ける。 */
const byId = (track: Track) => ({ id: track.id });

/** − / ＋ ボタンの向き。 */
export type Direction = -1 | 1;

// 選べる値は、Rust のパラメータの表から生成されたもの (ここに書かない)。
export const INSTRUMENTS: readonly Instrument[] = CHOICES.instrument;
export const DISTORTIONS: readonly Distortion[] = CHOICES.distortion;
export const FILTERS: readonly Filter[] = CHOICES.filter;

/** Gain の 1 刻み (dB)。 */
const GAIN_STEP_DB = 3;
/** Drive の 1 刻み (dB)。 */
const DRIVE_STEP_DB = 6;

// − / ＋ と「足す」は、いまの値から決まる操作 (Intent): 送る直前の中身から作るので、答えを待たずに続けて押しても積み重なる。

export const stepTempo =
  (direction: Direction): Intent =>
  (project) => ({ type: "tempo_set", bpm: tempoAtStart(project) + direction });

export const addTrack: Intent = (project) => ({ type: "track_add", name: `Track ${project.tracks.length + 1}` });

/** 音声ファイルをクリップとして置くトラック。 */
export const addAudioTrack: Intent = (project) => ({
  type: "audio_track_add",
  name: `Audio ${project.tracks.filter(({ role }) => role === "audio").length + 1}`,
});

export const addScene: Intent = (project) => ({ type: "scene_add", name: `Scene ${project.scenes.length + 1}` });

export const launchScene = (scene: Scene): ScreenCommand => ({ type: "scene_launch", scene: { id: scene.id } });

export const UNDO: ScreenCommand = { type: "undo" };
export const REDO: ScreenCommand = { type: "redo" };

/**
 * デバイスのパラメータ 1 つを書き換える。トラックもデバイスも ID で指す (`id:7`): CLI がチェーンを並べ替えても、
 * 同じデバイスを指し続ける。
 */
const setParam = (track: Track, device: Placed<DeviceKind>, param: FreeParam, value: ParamValue): ScreenCommand => ({
  type: "device_set_param",
  track: byId(track),
  device: { id: device.id },
  param,
  value,
});

/** `project` の中の、いまのそのデバイス (同じ ID で、同じ種類のもの)。もう無ければ undefined。 */
function current<K extends DeviceKind>(project: Project, track: Track, device: Placed<K>): Placed<K> | undefined {
  const devices = project.tracks.find((candidate) => candidate.id === track.id)?.devices ?? [];
  return devices.find(
    (candidate): candidate is Placed<K> => candidate.id === device.id && candidate.kind === device.kind,
  );
}

/** デバイスの数のパラメータを、いまの値から 1 刻み動かす。デバイスがもう無ければ、何も送らない。 */
const step = <K extends DeviceKind>(
  track: Track,
  device: Placed<K>,
  param: FreeParam,
  next: (now: Placed<K>) => number,
): Stepped => ({
  of: { type: "device_param", track: byId(track), device: { id: device.id }, param },
  stepped: (project) => {
    const now = current(project, track, device);
    return now === undefined ? null : setParam(track, now, param, next(now));
  },
});

export const setInstrument = (track: Track, device: Placed<"instrument">, instrument: Instrument): ScreenCommand =>
  setParam(track, device, "instrument", instrument);

export const setDistortion = (track: Track, device: Placed<"drive">, distortion: Distortion): ScreenCommand =>
  setParam(track, device, "distortion", distortion);

export const setFilter = (track: Track, device: Placed<"filter">, filter: Filter): ScreenCommand =>
  setParam(track, device, "filter", filter);

export const stepGain = (track: Track, device: Placed<"gain">, direction: Direction): Stepped =>
  step(track, device, "gain_db", (now) => now.gain_db + direction * GAIN_STEP_DB);

export const stepDrive = (track: Track, device: Placed<"drive">, direction: Direction): Stepped =>
  step(track, device, "drive_db", (now) => now.drive_db + direction * DRIVE_STEP_DB);

export const stepCrushBits = (track: Track, device: Placed<"crush">, direction: Direction): Stepped =>
  step(track, device, "crush_bits", (now) => stepBits(now.crush_bits, direction));

export const stepCrushRate = (track: Track, device: Placed<"crush">, direction: Direction): Stepped =>
  step(track, device, "crush_rate_hz", (now) => stepRate(now.crush_rate_hz, direction));

export const stepTrackCutoff = (track: Track, device: Placed<"filter">, direction: Direction): Stepped =>
  step(track, device, "cutoff_hz", (now) => stepCutoff(now.cutoff_hz, direction));

export const stepTrackResonance = (track: Track, device: Placed<"filter">, direction: Direction): Stepped =>
  step(track, device, "resonance", (now) => stepResonance(now.resonance, direction));

/** テンポの表示 ("120.00")。 */
/** 曲の頭のテンポ。 */
export const tempoText = (project: Pick<Project, "tempo">): string => formatTempo(tempoAtStart(project));
export const formatTempo = (bpm: number): string => bpm.toFixed(2);

/** dB の表示 (小数なし)。 */
export const formatDb = (db: number): string => db.toFixed(0);

/** レゾナンスの表示 (小数 1 桁)。 */
export const formatResonance = (amount: number): string => amount.toFixed(1);

/** クラッシャーの値の表示。0 はオフ。 */
export const formatBits = (bits: number): string => (bits === 0 ? "off" : String(bits));
export const formatRate = (hz: number): string => (hz === 0 ? "off" : formatHz(hz));

/** トラック番号の表示 ("01")。 */
export const formatTrackNumber = (track: number): string => String(track).padStart(2, "0");
