import { expect, test } from "vitest";
import { audioClip, BREAK, loops } from "../test/clipFixtures";
import { project, track, view } from "../test/fixtures";
import { samplerDevice } from "../test/samplerFixture";
import type { View } from "../types";
import { displaced } from "./displaced";
import { clipKey, sendKey } from "./knobs";

const TWIN = { ...BREAK, id: 71 };
/** クリップ (ID 51) も、サンプラー (ID 1001) も、音 `asset` を鳴らす。 */
const playing = (asset: number, gain = 0): View => {
  const clip = audioClip({ id: 51, asset });
  const tracks = [
    loops([{ ...clip, audio: { ...clip.audio, gain_db: gain } }]),
    track({ devices: [samplerDevice(asset)] }),
  ];
  return view({ project: project({ tracks, assets: [BREAK, TWIN] }) });
};

test("any value of a clip belongs to its sound, even one with the same content", () => {
  expect(displaced(clipKey(51), ["clip_gain_db"], playing(70), playing(71))).toBe(true);
  expect(displaced(clipKey(51), ["clip_gain_db"], playing(70), playing(70, 3))).toBe(false);
  expect(displaced(clipKey(51), ["clip_start"], playing(70), view())).toBe(true);
});

test("of a sampler, only the places in the sound do; a send has no sound", () => {
  expect(displaced(1001, ["smp_start"], playing(70), playing(71))).toBe(true);
  expect(displaced(1001, ["smp_gain_db"], playing(70), playing(71))).toBe(false);
  expect(displaced(sendKey(1, 2), ["level_db"], playing(70), playing(71))).toBe(false);
});
