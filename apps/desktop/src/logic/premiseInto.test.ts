import { expect, test } from "vitest";
import { clip, project, track, view } from "../test/fixtures";
import { asset, samplerDevice } from "../test/samplerFixture";
import type { ImportTarget, Project } from "../types";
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
