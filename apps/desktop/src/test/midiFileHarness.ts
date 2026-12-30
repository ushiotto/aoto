// MIDI ファイルを置く・書く画面のテストの土台 (appMidiFiles.test.tsx と、押して回るテスト)。
import type { MidiListing, MidiTrack } from "../types";

const FIT = { notes: 12, late: 0, empty: 0, cut: 0 };
export const midiTrack = (change: Partial<MidiTrack> = {}): MidiTrack => ({
  number: 2,
  name: "Bass",
  fit: FIT,
  beats: 16,
  low: 36,
  high: 60,
  channels: [1],
  extras: [],
  ...change,
});
/** 1 番めは置けるノートがなく、2 番めは置け、3 番めはチャンネルが 2 つあって、入らないものもある。 */
export const LISTING: MidiListing = {
  tracks: [
    midiTrack({ number: 1, name: "Late", fit: { ...FIT, notes: 0, late: 3 } }),
    midiTrack(),
    midiTrack({ number: 3, name: "Drums", channels: [1, 10], extras: ["pitch_bend"], fit: { ...FIT, cut: 1 } }),
  ],
  more: 0,
  tempo: 174,
  tempos: 1,
  meter: [4, 4],
  meters: 1,
};
export const PLACED = { track: 11, scene: 1, fit: { ...FIT, cut: 1 }, extras: ["pitch_bend" as const] };
export const WRITTEN = { tracks: 1, notes: 12, nested: 0, sounds: 2, envelopes: 0 };
