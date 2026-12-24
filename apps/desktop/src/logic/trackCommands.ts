// トラック・シーン・テンポを画面から動かすときの Command と、値の表示。DOM に依存しない。
import type { Command, Distortion, Filter, Instrument, Project, Track } from "../types";
import { formatHz, stepBits, stepCutoff, stepRate, stepResonance } from "./sound";

/** − / ＋ ボタンの向き。 */
export type Direction = -1 | 1;

export const INSTRUMENTS: Instrument[] = ["saw", "kick", "hat"];
export const DISTORTIONS: Distortion[] = ["fold", "clip"];
export const FILTERS: Filter[] = ["off", "lowpass", "highpass", "bandpass"];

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

export const launchScene = (scene: number): Command => ({ type: "scene_launch", scene });

export const UNDO: Command = { type: "undo" };
export const REDO: Command = { type: "redo" };

export const setInstrument = (track: number, instrument: Instrument): Command => ({
  type: "track_set_instrument",
  track,
  instrument,
});

export const setDistortion = (track: number, distortion: Distortion): Command => ({
  type: "track_set_distortion",
  track,
  distortion,
});

export const setFilter = (track: number, filter: Filter): Command => ({ type: "track_set_filter", track, filter });

export const stepGain = (track: number, state: Track, direction: Direction): Command => ({
  type: "track_set_gain",
  track,
  db: state.gain_db + direction * GAIN_STEP_DB,
});

export const stepDrive = (track: number, state: Track, direction: Direction): Command => ({
  type: "track_set_drive",
  track,
  db: state.drive_db + direction * DRIVE_STEP_DB,
});

export const stepCrushBits = (track: number, state: Track, direction: Direction): Command => ({
  type: "track_set_crush_bits",
  track,
  bits: stepBits(state.crush_bits, direction),
});

export const stepCrushRate = (track: number, state: Track, direction: Direction): Command => ({
  type: "track_set_crush_rate",
  track,
  hz: stepRate(state.crush_rate_hz, direction),
});

export const stepTrackCutoff = (track: number, state: Track, direction: Direction): Command => ({
  type: "track_set_cutoff",
  track,
  hz: stepCutoff(state.cutoff_hz, direction),
});

export const stepTrackResonance = (track: number, state: Track, direction: Direction): Command => ({
  type: "track_set_resonance",
  track,
  amount: stepResonance(state.resonance, direction),
});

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
