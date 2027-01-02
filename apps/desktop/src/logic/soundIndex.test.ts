import { knownClips } from "./clips";
import { expect, test } from "vitest";
import { audioClip } from "../test/clipFixtures";
import { project, scenesOf, track, view } from "../test/fixtures";
import { asset } from "../test/samplerFixture";
import type { SampleState, View } from "../types";
import { slotLook } from "./slotLook";
import { assetIn, fileIn, sampleIn } from "./soundIndex";

const NOTHING_CARRIED = { carry: null, markAt: () => null, labelAt: () => "" };
const SOUNDS = 64;

/** 64 トラック × 8 クリップで、音が 64 種類の曲。`read` は、音の ID が読まれるたびに呼ばれる。 */
function song(read: () => void): View {
  const watched = <T extends object>(one: T, key: keyof T): T => {
    const value = one[key];
    return Object.defineProperty({ ...one }, key, {
      enumerable: true,
      get: () => {
        read();
        return value;
      },
    });
  };
  const assets = Array.from({ length: SOUNDS }, (_, index) => asset(index + 1, `${index}.wav`));
  const samples = assets.map(({ id }): SampleState => ({
    asset: id,
    state: "ready",
    bytes: 1,
    form: "sound" as const,
    broken_samples: 0,
  }));
  const tracks = Array.from({ length: 64 }, (_, at) => {
    const clips = Array.from({ length: 8 }, (__, scene) =>
      audioClip({ id: 1000 + at * 8 + scene, asset: ((at * 8 + scene) % SOUNDS) + 1 }),
    );
    return track({ id: 10_000 + at * 20, role: "audio", clips });
  });
  return view({
    project: project({ scenes: scenesOf(8), tracks, assets: assets.map((one) => watched(one, "id")) }),
    samples: samples.map((one) => watched(one, "asset")),
  });
}

/** 全部のスロットの見た目の、音のところ。 */
const sounds = (shown: View) =>
  shown.project.tracks.flatMap((own) =>
    shown.project.scenes.map((scene, index) => {
      const scenery = {
        view: shown,
        track: own,
        active: [],
        moving: false,
        selected: null,
        carrying: NOTHING_CARRIED,
      };
      return slotLook(scenery, { scene, clip: knownClips(own)[index] ?? null, number: index + 1 }).sound;
    }),
  );

test("the looks of 512 slots read the id of each sound a few times, not once for every slot", () => {
  let reads = 0;
  const shown = song(() => {
    reads += 1;
  });
  reads = 0;
  const looks = sounds(shown);
  expect(looks).toHaveLength(512);
  expect(looks[9]).toMatchObject({ asset: 10, sha256: "10", ready: true });
  // 索引を作るときに、音 1 つと状態 1 つで 1 度ずつ。あとは、見た目に書くときの、スロット 1 つに 2 度まで。
  expect(reads).toBeLessThanOrEqual(2 * SOUNDS + 2 * 512);
  // 同じ表示をもう 1 度描いても、索引は作り直さない。
  reads = 0;
  sounds(shown);
  expect(reads).toBeLessThanOrEqual(2 * 512);
});

test("a new list is looked up anew, and what is not in it is not found", () => {
  const [kick, snare] = [asset(1, "kick.wav"), asset(2, "snare.wav")];
  const before = [kick];
  expect(assetIn(before, 1)).toBe(kick);
  expect(assetIn(before, 2)).toBeUndefined();
  expect(assetIn([kick, snare], 2)).toBe(snare);
  expect(assetIn([], 1)).toBeUndefined();
  expect([assetIn(undefined, 1), sampleIn(undefined, 1), fileIn(undefined, 1)]).toEqual([
    undefined,
    undefined,
    undefined,
  ]);
});
