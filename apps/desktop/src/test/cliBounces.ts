// トラックのバウンスと、クリップを切る依頼、MIDI ファイルの依頼の例 (src/test/cliExamples.ts の続き)。
import type { Request, SliceBy } from "../types";

const SEEN = { expected_document: "9f3c2a1b00e4d571.0", expected_revision: 12 } as const;

const PLACE = { track: { id: 7 }, scene: { id: 3 } } as const;

const slice = (by: SliceBy) => ({ op: "clip_slice", order: { ...PLACE, by }, ...SEEN }) as const;

export const BOUNCES: Request[] = [
  { op: "midi_read", path: "/tmp/tune.mid" },
  { op: "midi_import", order: { path: "/tmp/tune.mid", from: 1, ...PLACE }, ...SEEN },
  { op: "midi_import", order: { path: "/tmp/tune.mid", from: 2, channel: 10, track: 1, scene: 2 } },
  { op: "midi_import", order: { path: "/tmp/tune.mid", from: 1, ...PLACE, tempos_at: 16 }, ...SEEN },
  {
    op: "midi_import",
    order: { path: "/tmp/tune.mid", from: 1, track: 1, scene: 2, tempos_at: { bar: 5, beat: 1, tick: 0 } },
  },
  { op: "midi_export", order: { out: "/tmp/song.mid", what: { type: "song" } } },
  { op: "midi_export", order: { out: "/tmp/bass.mid", what: { type: "clip", ...PLACE } } },
  { op: "midi_export", order: { out: "/tmp/bass.mid", what: { type: "clip", track: 1, scene: { clip: 17 } } } },
  { op: "bounce", order: { track: { id: 7 }, what: { type: "song" }, replace: false }, ...SEEN },
  {
    op: "bounce",
    order: {
      track: { id: 7 },
      what: { type: "clip", scene: { id: 3 }, turns: 4, settled: true },
      replace: true,
      sample_rate: 44100,
    },
    ...SEEN,
  },
  {
    op: "table_cut",
    order: {
      source: { type: "asset", asset: { id: 4 } },
      track: { id: 7 },
      cycle: { type: "pitch" },
      waves: 64,
      fade: 0.125,
    },
    ...SEEN,
  },
  {
    op: "table_cut",
    order: {
      source: { type: "file", path: "/tmp/my voice.wav", seen: "a1b2" },
      track: 1,
      start: 4800,
      end: 96_000,
      cycle: { type: "note", note: 45 },
      waves: 32,
      fade: 0,
      dry_run: true,
      outline: true,
    },
  },
  {
    op: "table_cut",
    order: {
      source: { type: "file", path: "/tmp/kick.wav" },
      track: 1,
      cycle: { type: "frames", frames: 600 },
      waves: 1,
      fade: 1,
    },
  },
  slice({ type: "hits" }),
  { op: "clip_slice", order: { ...PLACE, by: { type: "grid", beats: 0.5 }, dry_run: true }, ...SEEN },
  slice({ type: "at", frames: [24000, 48000] }),
  { op: "clip_hear", track: { id: 7 }, scene: { id: 3 }, start: 0, end: 6000, over: false, ...SEEN },
  { op: "clip_hear", track: 2, scene: 1, start: 48_000, end: 96_001, over: true },
];
