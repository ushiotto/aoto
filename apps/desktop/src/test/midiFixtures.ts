// MIDI の入力の状態の見本。
import type { MidiPort, MidiStatus } from "../types";

/** つながっていて、使っている MIDI の入力。 */
export const midiPort = (overrides: Partial<MidiPort> = {}): MidiPort => ({
  id: "101",
  name: "Keys",
  state: "open",
  received: 0,
  last: null,
  ...overrides,
});

export const midiStatus = (overrides: Partial<MidiStatus> = {}): MidiStatus => ({
  serial: 1,
  inputs: "all",
  ports: [midiPort()],
  lost: 0,
  learning: null,
  waiting: [],
  learns: 0,
  missed: 0,
  unavailable: null,
  ...overrides,
});
