import { expect, test } from "vitest";
import { midiPort, midiStatus } from "../test/midiFixtures";
import type { MidiMessage } from "../types";
import { activityText, allChange, messageText, midiNotice, newerMidi, portChange } from "./midi";

const two = [midiPort(), midiPort({ id: "-7", name: "Pads" })];

test("the newest status wins whichever order it arrives in", () => {
  const [old, late] = [midiStatus({ serial: 4 }), midiStatus({ serial: 5 })];
  expect(newerMidi(null, old)).toBe(old);
  expect(newerMidi(old, late)).toBe(late);
  expect(newerMidi(late, old)).toBe(late);
  // 同じ番号なら、あとに届いたほう (中身は同じ)。
  const same = midiStatus({ serial: 5 });
  expect(newerMidi(late, same)).toBe(same);
});

test("switching one input off keeps the others, and an unplugged choice survives", () => {
  expect(portChange("-7")(midiStatus({ ports: two }))).toEqual({ only: ["101"] });
  const gone = midiPort({ id: "gone", name: "gone", state: "missing" });
  const some = midiStatus({ inputs: { only: ["gone"] }, ports: [...two, gone] });
  expect(portChange("-7")(some)).toEqual({ only: ["gone", "-7"] });
  expect(portChange("gone")(some)).toEqual({ only: [] });
});

test("leaving 'all' keeps what is there, and entering it takes everything", () => {
  expect(allChange(midiStatus({ ports: two }))).toEqual({ only: ["101", "-7"] });
  expect(allChange(midiStatus({ inputs: { only: [] } }))).toBe("all");
});

test.each<[MidiMessage, string]>([
  [{ type: "note_on", channel: 0, key: 60, velocity: 100 }, "ch1 C3 on 100"],
  [{ type: "note_off", channel: 15, key: 61 }, "ch16 C#3 off"],
  [{ type: "control", channel: 1, controller: 64, value: 127 }, "ch2 CC64 127"],
  [{ type: "bend", channel: 0, value: -8192 }, "ch1 bend -8192"],
])("a message reads as %s", (message, text) => {
  expect(messageText(message)).toBe(text);
});

test("a port shows what arrived, or why nothing can", () => {
  const last: MidiMessage = { type: "note_off", channel: 0, key: 60 };
  expect(activityText(midiPort({ received: 3, last }))).toBe("3 件 · ch1 C3 off");
  expect(activityText(midiPort())).toBe("まだ何も届いていません");
  expect(activityText(midiPort({ state: "off" }))).toBe("使わない");
  expect(activityText(midiPort({ state: "missing" }))).toBe("つながっていません");
  expect(activityText(midiPort({ state: "failed" }))).toBe("開けません");
});

test("the notice says what is wrong first", () => {
  expect(midiNotice(null, null)?.error).toBe(false);
  expect(midiNotice(null, "no")?.text).toContain("no");
  expect(midiNotice(midiStatus({ unavailable: "gone", lost: 2 }), null)?.text).toContain("gone");
  expect(midiNotice(midiStatus({ lost: 2 }), null)?.text).toContain("2 件");
  expect(midiNotice(midiStatus({ ports: [] }), null)?.error).toBe(false);
  expect(midiNotice(midiStatus(), null)).toBeNull();
});
