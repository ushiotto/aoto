// 音声の設定の欄の、MIDI の入力。
import { act, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { answering, holdNextAnswer, renderApp, requests, serve } from "./appHarness";
import type { MidiStatus } from "../types";
import { audioStatus } from "./fixtures";
import { midiPort, midiStatus } from "./midiFixtures";

vi.mock(import("../api"));

beforeEach(() => {
  serve();
});

const pads = midiPort({ id: "-7", name: "Pads" });

/** アプリが、MIDI の入力の状態を知らせてきた。 */
function tellMidi(status: MidiStatus) {
  act(() => vi.mocked(api.onMidiChanged).mock.lastCall?.[0](status));
}

async function openInputs() {
  const user = await renderApp();
  await user.click(await screen.findByRole("button", { name: "音声の設定" }));
  await user.click(screen.getByRole("button", { name: "MIDI" }));
  const inputs = within(screen.getByRole("region", { name: "MIDI の入力" }));
  await inputs.findByRole("button", { name: "Keys" });
  return { user, inputs };
}

test("MIDI is not listened to until its face is shown, and stops when it is not", async () => {
  const stop = vi.fn<() => void>();
  vi.mocked(api.onMidiChanged).mockResolvedValue(stop);
  const user = await renderApp();
  await screen.findByText("audio 48k");
  expect(api.onMidiChanged).not.toHaveBeenCalled();
  await user.click(screen.getByRole("button", { name: "音声の設定" }));
  expect(api.onMidiChanged).not.toHaveBeenCalled();
  await user.click(screen.getByRole("button", { name: "MIDI" }));
  await screen.findByRole("button", { name: "Keys" });
  expect(stop).not.toHaveBeenCalled();
  await user.click(screen.getByRole("button", { name: "Audio" }));
  expect(stop).toHaveBeenCalledOnce();
});

test("what arrives is shown, and an older notice does not undo it", async () => {
  const { inputs } = await openInputs();
  const last = { type: "note_on", channel: 0, key: 60, velocity: 90 } as const;
  tellMidi(midiStatus({ serial: 3, ports: [midiPort({ received: 1, last }), pads] }));
  expect(inputs.getByText("1 件 · ch1 C3 on 90")).toBeDefined();
  tellMidi(midiStatus({ serial: 2 }));
  expect(inputs.getByRole("button", { name: "Pads" })).toBeDefined();
  expect(requests()).toEqual([]);
});

test("each choice sends one midi-set, made from the newest status", async () => {
  const { user, inputs } = await openInputs();
  tellMidi(midiStatus({ serial: 2, ports: [midiPort(), pads] }));
  expect(inputs.getByRole("button", { name: "すべて使う" }).getAttribute("aria-pressed")).toBe("true");
  const off = { ...pads, state: "off" } as const;
  const chosen = midiStatus({ serial: 3, inputs: { only: ["101"] }, ports: [midiPort(), off] });
  answering({ audio: { status: audioStatus(), midi: chosen } });
  await user.click(inputs.getByRole("button", { name: "Pads" }));
  expect(requests()).toEqual([{ op: "midi_set", inputs: { only: ["101"] } }]);
  expect(await screen.findByText("$ aoto --live midi-set 101")).toBeDefined();
  expect(inputs.getByText("使わない")).toBeDefined();
  expect(inputs.getByRole("button", { name: "Pads" }).getAttribute("aria-pressed")).toBe("false");
  // 知らせを待たずに、答えの状態から次を作る。
  await user.click(inputs.getByRole("button", { name: "Keys" }));
  expect(requests().at(-1)).toEqual({ op: "midi_set", inputs: { only: [] } });
});

test("two quick choices do not undo each other: the second is made from the answer to the first", async () => {
  const { user, inputs } = await openInputs();
  tellMidi(midiStatus({ serial: 2, ports: [midiPort(), pads] }));
  const off = { ...pads, state: "off" } as const;
  const chosen = midiStatus({ serial: 3, inputs: { only: ["101"] }, ports: [midiPort(), off] });
  answering({ audio: { status: audioStatus(), midi: chosen } });
  const release = holdNextAnswer();
  await user.click(inputs.getByRole("button", { name: "Pads" }));
  await user.click(inputs.getByRole("button", { name: "Keys" }));
  expect(requests()).toHaveLength(1);
  release();
  await vi.waitFor(() => {
    expect(requests()).toHaveLength(2);
  });
  expect(requests()).toEqual([
    { op: "midi_set", inputs: { only: ["101"] } },
    { op: "midi_set", inputs: { only: [] } },
  ]);
});

test("a refused choice changes nothing on the panel", async () => {
  const { user, inputs } = await openInputs();
  answering({ kind: "audio", message: "there is no MIDI input" });
  await user.click(inputs.getByRole("button", { name: "Keys" }));
  expect(await screen.findByText(/there is no MIDI input/u)).toBeDefined();
  expect(inputs.getByRole("button", { name: "Keys" }).getAttribute("aria-pressed")).toBe("true");
});
