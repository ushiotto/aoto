import { expect, test } from "vitest";
import { project, track } from "../test/fixtures";
import { drumTrack, padOn } from "../test/padFixture";
import { samplerDevice } from "../test/samplerFixture";
import { usersOf } from "./assetUse";

test("a sampler and a pad use their sounds, also behind another source", () => {
  const sampler = track({ id: 1, devices: [samplerDevice(40)] });
  const drums = drumTrack([padOn(1, 36, 41)]);
  const hidden = { ...drumTrack([padOn(2, 36, 42)], "saw"), id: 12 };
  const all = project({ tracks: [sampler, drums, hidden] });
  expect([40, 41, 42, 43].map((id) => usersOf(all, id).map((own) => own.id))).toEqual([[1], [10], [12], []]);
});
