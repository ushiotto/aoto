// トラック・シーン・テンポを画面から動かすときの Command と、値の表示。DOM に依存しない。
import type {
  Command,
  DeviceKind,
  Distortion,
  Filter,
  Instrument,
  ParamId,
  ParamValue,
  Project,
  Scene,
  Track,
} from "../types";
import { CHOICES } from "../parameters";
import type { Placed } from "./chain";
import { formatHz, stepBits, stepCutoff, stepRate, stepResonance } from "./sound";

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

export const stepTempo = (project: Project, direction: Direction): Command => ({
  type: "tempo_set",
  bpm: project.tempo + direction,
});

export const addTrack = (project: Project): Command => ({
  type: "track_add",
  name: `Track ${project.tracks.length + 1}`,
});

export const addScene = (project: Project): Command => ({
  type: "scene_add",
  name: `Scene ${project.scenes.length + 1}`,
});

export const launchScene = (scene: Scene): Command => ({ type: "scene_launch", scene: { id: scene.id } });

export const UNDO: Command = { type: "undo" };
export const REDO: Command = { type: "redo" };

/**
 * デバイスのパラメータ 1 つを書き換える。トラックもデバイスも ID で指す (`id:7`): CLI がチェーンを並べ替えても、
 * 同じデバイスを指し続ける。
 */
const setParam = (track: Track, device: Placed<DeviceKind>, param: ParamId, value: ParamValue): Command => ({
  type: "device_set_param",
  track: byId(track),
  device: { id: device.id },
  param,
  value,
});

export const setInstrument = (track: Track, device: Placed<"instrument">, instrument: Instrument): Command =>
  setParam(track, device, "instrument", instrument);

export const setDistortion = (track: Track, device: Placed<"drive">, distortion: Distortion): Command =>
  setParam(track, device, "distortion", distortion);

export const setFilter = (track: Track, device: Placed<"filter">, filter: Filter): Command =>
  setParam(track, device, "filter", filter);

export const stepGain = (track: Track, device: Placed<"gain">, direction: Direction): Command =>
  setParam(track, device, "gain_db", device.gain_db + direction * GAIN_STEP_DB);

export const stepDrive = (track: Track, device: Placed<"drive">, direction: Direction): Command =>
  setParam(track, device, "drive_db", device.drive_db + direction * DRIVE_STEP_DB);

export const stepCrushBits = (track: Track, device: Placed<"crush">, direction: Direction): Command =>
  setParam(track, device, "crush_bits", stepBits(device.crush_bits, direction));

export const stepCrushRate = (track: Track, device: Placed<"crush">, direction: Direction): Command =>
  setParam(track, device, "crush_rate_hz", stepRate(device.crush_rate_hz, direction));

export const stepTrackCutoff = (track: Track, device: Placed<"filter">, direction: Direction): Command =>
  setParam(track, device, "cutoff_hz", stepCutoff(device.cutoff_hz, direction));

export const stepTrackResonance = (track: Track, device: Placed<"filter">, direction: Direction): Command =>
  setParam(track, device, "resonance", stepResonance(device.resonance, direction));

/** テンポの表示 ("120.00")。 */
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
