import { expect, test } from "vitest";
import { clip, project, track, view } from "../test/fixtures";
import { padOn as pad } from "../test/padFixture";
import { asset, samplerDevice } from "../test/samplerFixture";
import type { ImportTarget, Instrument, Pad, Project } from "../types";
import { intoObjection } from "./premiseInto";

const drums = (sample: number | null) => track({ id: 10, devices: [samplerDevice(sample)] });
const voice = (filled: boolean) =>
  track({ id: 12, role: "audio", devices: [], clips: [filled ? clip({ id: 5 }) : null, null] });
const assets = [asset(70, "a.wav"), asset(71, "b.wav")];
const songOf = (sample: number | null, filled: boolean) => project({ tracks: [drums(sample), voice(filled)], assets });
const SEEN = songOf(70, false);
const why = (into: ImportTarget, now: Project) => intoObjection(into, view({ project: SEEN }), view({ project: now }));

const at = (id: number): ImportTarget => ({ type: "new_audio_track", scene: { id } });

test("a slot must still be empty", () => {
  const slot: ImportTarget = { type: "slot", track: { id: 12 }, scene: { id: 1 } };
  expect(why(slot, SEEN)).toBeNull();
  expect(why(slot, songOf(70, true))).toContain("もう空ではない");
});

test("a table goes to the instrument and the table that were seen", () => {
  const table: ImportTarget = { type: "table", track: { id: 10 } };
  const holding = (id: number | null, instrument: Instrument = "sampler") =>
    project({ tracks: [track({ id: 10, devices: [{ ...samplerDevice(70), instrument, table: id }] })], assets });
  expect(why(table, SEEN)).toBeNull();
  expect(why(table, holding(71))).toContain("表が替わって");
  expect(why(table, holding(null, "saw"))).toContain("音源か表");
  expect(why(table, project({ tracks: [], assets }))).toContain("もう無い");
});

test("a sampler must still be there, with the sound that was seen", () => {
  const sampler: ImportTarget = { type: "sampler", track: { id: 10 } };
  expect(why(sampler, SEEN)).toBeNull();
  expect(why(sampler, songOf(71, false))).toContain("別の音");
  expect(why(sampler, project({ tracks: [], assets }))).toContain("もう無い");
});

test("a new track needs its scene", () => {
  expect(why(at(1), SEEN)).toBeNull();
  expect(why(at(99), SEEN)).toContain("シーン");
});

const kit = (pads: Pad[], instrument: Instrument = "drums") =>
  project({ tracks: [track({ id: 10, devices: [{ ...samplerDevice(null), instrument }], pads })], assets });

test("a pad must still be there, with the sound that was seen", () => {
  const seen = view({ project: kit([pad(1, 36, 70)]) });
  const say = (into: ImportTarget, now: Project) => intoObjection(into, seen, view({ project: now }));
  const own: ImportTarget = { type: "pad", track: { id: 10 }, pad: { id: 1 } };
  expect(say(own, kit([pad(2, 20, 71), pad(1, 36, 70)]))).toBeNull();
  for (const now of [kit([pad(1, 36, 71)]), kit([]), kit([pad(1, 36, 70)], "saw"), project({ tracks: [], assets })])
    expect(say(own, now)).toContain("別の音");
  const added: ImportTarget = { type: "new_pad", track: { id: 10 }, note: 40 };
  expect(say(added, kit([]))).toBeNull();
  for (const now of [kit([pad(3, 40, null)]), kit([], "saw"), project({ tracks: [], assets })])
    expect(say(added, now)).toContain("そのノート");
});
