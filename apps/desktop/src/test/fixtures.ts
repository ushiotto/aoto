// テスト用のプロジェクト。必要なところだけ上書きして使う。
import type { Clip, Note, Project, Track, View } from "../types";

export function note(overrides: Partial<Note> = {}): Note {
  return { id: 100, pitch: 48, start: 1, length: 0.25, velocity: 100, ...overrides };
}

export function clip(overrides: Partial<Clip> = {}): Clip {
  return { id: 50, name: "Clip 1", length_beats: 4, notes: [], ...overrides };
}

export function track(overrides: Partial<Track> = {}): Track {
  return {
    id: 10,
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
    ...overrides,
  };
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
    ...overrides,
  };
}

/** `track` (ID) が `clip` (ID) を鳴らしている再生の状態。 */
export function playing(trackId: number, clipId: number): View["runtime"] {
  return { revision: 1, playing: [{ track: trackId, clip: clipId }] };
}
