// テスト用のプロジェクト。必要なところだけ上書きして使う。
import type { View } from "../api";
import type { Clip, Note, Project, Track } from "../types";

export function note(overrides: Partial<Note> = {}): Note {
  return { pitch: 48, start: 1, length: 0.25, velocity: 100, ...overrides };
}

export function clip(overrides: Partial<Clip> = {}): Clip {
  return { name: "Clip 1", length_beats: 4, notes: [], ...overrides };
}

export function track(overrides: Partial<Track> = {}): Track {
  return {
    name: "Bass",
    gain_db: 0,
    drive_db: 0,
    instrument: "saw",
    distortion: "fold",
    crush_bits: 0,
    crush_rate_hz: 0,
    filter: "off",
    cutoff_hz: 1000,
    resonance: 0.5,
    clips: [null, null],
    playing: null,
    ...overrides,
  };
}

export function project(overrides: Partial<Project> = {}): Project {
  return {
    tempo: 120,
    tracks: [track({ clips: [clip({ name: "Riff" }), null] }), track({ name: "Drums", instrument: "kick" })],
    scenes: [{ name: "Intro" }, { name: "Drop" }],
    ...overrides,
  };
}

export function view(overrides: Partial<View> = {}): View {
  return { project: project(), path: null, dirty: false, ...overrides };
}
