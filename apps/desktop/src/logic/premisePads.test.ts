import { expect, test } from "vitest";
import { project, view } from "../test/fixtures";
import { drumTrack, padOn } from "../test/padFixture";
import { chainOfRack, rackOf } from "../test/rackFixtures";
import { asset } from "../test/samplerFixture";
import type { Asset, Instrument, Pad } from "../types";
import type { SentCommand } from "./action";
import { addPad, clearPads, removePad, renamePad, setPadKeys, setPadParam, setPadSample } from "./pads";
import { checkedRequest } from "./premise";

const [KICK, SNARE] = [asset(70, "kick.wav"), asset(71, "snare.wav")];
const OWN = padOn(1, 36, 70);
const song = (pads: Pad[], instrument?: Instrument, assets: Asset[] = [KICK, SNARE]) =>
  view({ project: project({ tracks: [drumTrack(pads, instrument)], assets }) });
const TRACK = drumTrack([OWN]);
const sent = (command: SentCommand, now: ReturnType<typeof song>, seen = song([OWN])) =>
  checkedRequest([command], seen, now) !== null;
const NONE = view({ project: project({ tracks: [], assets: [KICK, SNARE] }) });

test("a pad is added where the note is as it was seen", () => {
  const add = addPad(TRACK, 38, SNARE);
  expect(add).toEqual({ type: "pad_add", track: { id: 10 }, note: 38, asset: { id: 71 } });
  expect(addPad(TRACK, 38, null)).not.toHaveProperty("asset");
  expect(sent(add, song([OWN, padOn(2, 40, 70)]))).toBe(true);
  expect(sent(add, song([OWN, padOn(2, 38, 70)]))).toBe(false);
  expect(sent(add, song([OWN], "saw"))).toBe(false);
  expect(sent(add, song([OWN], "drums", [KICK]))).toBe(false);
  expect(sent(add, song([OWN], "drums", [KICK, asset(71, "snare.wav", "other")]))).toBe(false);
  expect(sent(add, NONE)).toBe(false);
});

test("removing and moving a pad need the pad that was seen: its sound, note and strengths", () => {
  for (const command of [removePad(TRACK, OWN), setPadKeys(TRACK, OWN, { note: 40, low: 1, high: 64 })]) {
    expect(sent(command, song([padOn(9, 20, 70), OWN]))).toBe(true);
    for (const now of [padOn(1, 36, 71), padOn(1, 37, 70), padOn(1, 36, 70, { low: 9 }), padOn(2, 36, 70)])
      expect(sent(command, song([now]))).toBe(false);
    expect(sent(command, song([OWN], "saw"))).toBe(false);
  }
  const rename = renamePad(TRACK, OWN, "Kick");
  expect(sent(rename, song([padOn(1, 40, 71, { name: "x" })]))).toBe(true);
  expect(sent(rename, song([]))).toBe(false);
});

test("a sound is chosen for the pad that was seen, from the files that were seen", () => {
  const choose = setPadSample(TRACK, OWN, SNARE);
  expect(sent(choose, song([OWN]))).toBe(true);
  expect(sent(choose, song([padOn(1, 36, null)]))).toBe(false);
  expect(sent(choose, song([OWN], "drums", [KICK]))).toBe(false);
  expect(sent(setPadSample(TRACK, OWN, null), song([OWN]))).toBe(true);
  expect(sent(setPadSample(TRACK, OWN, null), song([]))).toBe(false);
});

test("clearing takes exactly the pads that were seen", () => {
  expect(sent(clearPads(TRACK), song([OWN]))).toBe(true);
  expect(sent(clearPads(TRACK), song([OWN, padOn(2, 38, 70)]))).toBe(false);
  expect(sent(clearPads(TRACK), song([]))).toBe(false);
  expect(sent(clearPads(TRACK), NONE)).toBe(false);
});

test("a value belongs to the pad, and a place in a sound to that sound", () => {
  const pan = setPadParam(TRACK, OWN, "pad_pan", 0.5);
  const start = setPadParam(TRACK, OWN, "smp_start", 0.5);
  expect(pan).toMatchObject({ type: "device_set_param", device: { pad: { id: 1 } }, param: "pad_pan", value: 0.5 });
  expect([sent(pan, song([padOn(1, 36, 71)])), sent(start, song([padOn(1, 36, 71)]))]).toEqual([true, false]);
  expect([sent(pan, song([OWN])), sent(start, song([OWN]))]).toEqual([true, true]);
  expect([sent(pan, song([])), sent(start, song([]))]).toEqual([false, false]);
});

const sentTo = (chain: { id: number } | null): SentCommand => ({
  type: "pad_set_chain",
  track: { id: 10 },
  pad: { id: 1 },
  chain,
});

test("a pad is sent to a chain only while the track has that chain", () => {
  const track = { ...TRACK, racks: [rackOf(80, chainOfRack(81, []))] };
  const seen = view({ project: project({ tracks: [track], assets: [KICK, SNARE] }) });
  expect(sent(sentTo({ id: 81 }), seen, seen)).toBe(true);
  expect(sent(sentTo({ id: 81 }), song([OWN]), seen)).toBe(false);
  expect(sent(sentTo(null), song([OWN]), seen)).toBe(true);
  expect(sent(sentTo(null), song([]), seen)).toBe(false);
});
