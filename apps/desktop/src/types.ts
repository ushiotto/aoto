// crates/aoto-core の型と対応させる。番号はすべて 1 始まり。
// TODO: Rust 側から自動生成に切り替える (手書きのずれを CI で防ぐ)。

export interface Note {
  pitch: number;
  start: number;
  length: number;
  velocity: number;
}

export interface Clip {
  name: string;
  length_beats: number;
  notes: Note[];
}

export interface Track {
  name: string;
  gain_db: number;
  drive_db: number;
  clips: (Clip | null)[];
  playing: number | null;
}

export interface Scene {
  name: string;
}

export interface Project {
  tempo: number;
  tracks: Track[];
  scenes: Scene[];
}

export type Command =
  | { type: "track_add"; name: string }
  | { type: "track_remove"; track: number }
  | { type: "track_rename"; track: number; name: string }
  | { type: "track_set_gain"; track: number; db: number }
  | { type: "track_set_drive"; track: number; db: number }
  | { type: "track_stop"; track: number }
  | { type: "scene_add"; name: string }
  | { type: "scene_launch"; scene: number }
  | { type: "clip_set"; track: number; scene: number; name: string }
  | { type: "clip_clear"; track: number; scene: number }
  | { type: "clip_set_length"; track: number; scene: number; beats: number }
  | { type: "note_add"; track: number; scene: number; pitch: number; start: number; length: number; velocity?: number }
  | { type: "notes_clear"; track: number; scene: number }
  | { type: "clip_launch"; track: number; scene: number }
  | { type: "tempo_set"; bpm: number }
  | { type: "undo" }
  | { type: "redo" };
