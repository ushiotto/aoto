// 押したものが誰に届くか (編集、LFO の Map、MIDI の割り当て) のテストの土台。Bass (10) に LFO が 2 つ。MIDI の待ちは、アプリ役が番号を付けて持つ。
import { act, fireEvent, screen } from "@testing-library/react";
import { vi } from "vitest";
import * as api from "../api";
import type { MidiStatus, Request, View } from "../types";
import { answering, requests, serve } from "./appHarness";
import { chainApp } from "./chainHarness";
import { audioStatus, view } from "./fixtures";
import { lfoSong } from "./lfoFixtures";
import { midiStatus } from "./midiFixtures";

export { dice } from "./dice";

/** アプリが、MIDI の状態を知らせてきた。 */
export function tellMidi(status: MidiStatus) {
  act(() => vi.mocked(api.onMidiChanged).mock.lastCall?.[0](status));
}

const PAN = { type: "track_mix", track: 10, param: "pan" } as const;
/** アプリの待ち。`refusing` なら、やめる依頼を断る。 */
export const midi = { status: midiStatus(), refusing: false };

const next = (learning: MidiStatus["learning"], learns: number) => {
  midi.status = midiStatus({ serial: midi.status.serial + 1, learning, learns });
  return midi.status;
};
/** 画面が開く前に、CLI が始めていた。 */
export const waitedAlready = () => next(PAN, 1);
/** CLI が `midi-learn` を始めた。画面には知らせが届く。 */
export const cliLearns = () => {
  tellMidi(next(PAN, midi.status.learns + 1));
};
/** 同じことが起きたが、知らせは、まだ届いていない。 */
export const learnedUnheard = () => next(null, midi.status.learns);
/** つまみが動いて、割り当てが済んだ (CLI がやめた)。 */
export const learned = () => {
  tellMidi(next(null, midi.status.learns));
};

/** `midi_learn` には、本物と同じく、番号の合う待ちだけを替えて答える。 */
function role(request: Request, current: View) {
  if (request.op === "midi_set") return { audio: { status: audioStatus(), midi: midi.status } };
  if (request.op !== "midi_learn") return chainApp(request, current);
  const { learning, learns } = midi.status;
  if (request.target === null) {
    if (midi.refusing) return { kind: "rejected" as const, message: "no" };
    if (learning !== null && (request.only === undefined || request.only === learns)) next(null, learns);
  } else next(PAN, learns + 1);
  return { audio: { status: audioStatus(), midi: midi.status } };
}

export function serveLfos(project = lfoSong()) {
  midi.status = midiStatus();
  midi.refusing = false;
  serve(view({ project }));
  answering(role);
  // 状態を読めば、いまの待ちが分かる。
  const others = vi.mocked(api.execute).getMockImplementation();
  vi.mocked(api.execute).mockImplementation(async (request) => {
    const outcome = await others?.(request);
    if (outcome === undefined) throw new Error("アプリ役がありません");
    if (request.op !== "midi_status" || !outcome.ok) return outcome;
    return { ok: true, view: { ...outcome.view, audio: { status: audioStatus(), midi: midi.status } } };
  });
}

export const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
export const dial = (name: string) => screen.getByRole("slider", { name });
export const MAP = "LFO 1 の先を、つまみを押して選ぶ";
export const LOUDER = "Bass の音量を上げる";
/** 送った操作の種類。 */
export const kinds = () => requests().map((request) => (request.op === "dispatch" ? request.command.type : request.op));

const POINTER = { button: 0, pointerId: 3 };
/** 押し下げて、放して、押したことになる (`detail` は、指で押した印)。 */
export const press = {
  down: (on: Element, more: object = {}) => fireEvent.pointerDown(on, { ...POINTER, ...more }),
  up: (on: Element, more: object = {}) => {
    fireEvent.pointerUp(on, { ...POINTER, ...more });
    fireEvent.click(on, { detail: 1, ...more });
  },
};
export const pressOn = (on: Element, more: object = {}) => {
  press.down(on, more);
  press.up(on, more);
};
/** フォーカスのあるところで、キーを押す。戻り値が false なら、ブラウザの既定の動きは止めてある。 */
export const key = (name: string, more: object = {}) =>
  fireEvent.keyDown(document.activeElement ?? document.body, { key: name, ...more });
