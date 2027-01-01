// MIDI ファイルを置く・書く画面のテストの土台 (appMidiFiles.test.tsx と、押して回るテスト)。
import { fireEvent, screen, within } from "@testing-library/react";
import { vi } from "vitest";
import * as api from "../api";
import type { MidiListing, MidiTrack, Request, View } from "../types";
import { answering, renderApp, requests, serve } from "./appHarness";
import { carryTo, settled } from "./fileCarry";
import { clip, project, track, view } from "./fixtures";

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
    midiTrack({
      number: 3,
      name: "Drums",
      channels: [1, 10],
      extras: ["pitch_bend"],
      fit: { ...FIT, cut: 1 },
    }),
  ],
  more: 0,
  tempo: 174,
  tempos: 1,
  meter: [4, 4],
  meters: 1,
};
export const PLACED = {
  track: 11,
  scene: 1,
  fit: { ...FIT, cut: 1 },
  extras: ["pitch_bend" as const],
  tempo_changes: 0,
};
export const WRITTEN = { tracks: 1, notes: 12, nested: 0, sounds: 2, envelopes: 0 };

export const PATH = "/tmp/break.mid";
export const RIFF = clip({ id: 50, name: "Riff" });
export const BASS = track({ id: 10, name: "Bass", clips: [RIFF, null] });
export const LEAD = track({ id: 11, name: "Lead", clips: [null, null] });
export const VOICE = track({ id: 12, name: "Voice", role: "audio", clips: [null, null] });
export const SONG = project({ tracks: [BASS, LEAD, VOICE] });
export const AT = { track: { id: 11 }, scene: { id: 1 } };

export const button = (name: string | RegExp) => screen.getByRole("button", { name });
export const press = async (name: string | RegExp) => {
  fireEvent.click(button(name));
  await settled();
};
export const dialog = () => within(screen.getByRole("alertdialog"));
export const escape = () => {
  fireEvent.keyDown(button("置く"), { key: "Escape" });
};
export const closed = () => screen.queryByRole("alertdialog") === null;
export const news = () => screen.queryByRole("region", { name: "MIDI ファイル" })?.textContent ?? null;
export const said = () => document.querySelector(".status")?.textContent;
export const sent = (op: Request["op"]) => requests().filter((request) => request.op === op);
/** 読むと `LISTING`、置くと `PLACED`、書くと `WRITTEN` を答える。 */
export const answer = (change: Partial<View> = {}) => {
  answering({ midi_listing: LISTING, midi_placed: PLACED, midi_written: WRITTEN, ...change });
};
export const drop = async (name: string, paths = [PATH]) => {
  carryTo(name, paths)();
  await settled();
};

/** 3 つのトラックの曲を開き、ファイルを選ぶと `PATH`、保存先は `/tmp/out.mid`。 */
export const begin = async () => {
  serve(view({ project: SONG }));
  vi.mocked(api.pickMidiFile).mockReset().mockResolvedValue(PATH);
  vi.mocked(api.pickMidiFileToSave).mockReset().mockResolvedValue("/tmp/out.mid");
  await renderApp();
  answer();
};
