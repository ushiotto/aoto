import { expect, test } from "vitest";
import { audioClip, BREAK, loops } from "../test/clipFixtures";
import { project, track } from "../test/fixtures";
import { samplerDevice } from "../test/samplerFixture";
import type { Asset, Project } from "../types";
import type { KnobParam } from "./chain";
import { holding, holdingSend, stillOn } from "./held";
import { clipKey, sendKey, type Owner } from "./owner";

const TWIN: Asset = { ...BREAK, id: 71 };
const MENDED: Asset = { ...BREAK, source: { ...BREAK.source, content: { bytes: 1, sha256: "mended" } } };
/** クリップ (ID 51) も、サンプラー (ID 1001) も、音 `asset` を鳴らす。 */
const playing = (asset: number, gain = 0, assets = [BREAK, TWIN]): Project => {
  const clip = audioClip({ id: 51, asset });
  const tracks = [
    loops([{ ...clip, audio: { ...clip.audio, gain_db: gain } }]),
    track({ devices: [samplerDevice(asset)] }),
  ];
  return project({ tracks, assets });
};
const still = (owner: Owner, param: KnobParam, now: Project) => stillOn(holding(playing(70), owner), [param], now);

test("any value of a clip belongs to its sound: the clip, the file and its content", () => {
  expect(still(clipKey(51), "clip_gain_db", playing(70, 3))).toBe(true);
  expect(still(clipKey(51), "clip_gain_db", playing(71))).toBe(false);
  expect(still(clipKey(51), "clip_start", playing(70, 0, [MENDED, TWIN]))).toBe(false);
  expect(still(clipKey(51), "clip_start", project())).toBe(false);
});

test("of a sampler, only the places in the sound do; a send has no sound", () => {
  expect(still(1001, "smp_start", playing(70))).toBe(true);
  expect(still(1001, "smp_start", playing(71))).toBe(false);
  expect(still(1001, "smp_gain_db", playing(71))).toBe(true);
  expect(holdingSend(1, 2)).toEqual({ owner: sendKey(1, 2), sound: null });
  expect(stillOn(holdingSend(1, 2), ["level_db"], playing(71))).toBe(true);
});
