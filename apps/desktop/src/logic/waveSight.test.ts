import { expect, test } from "vitest";
import { BREAK } from "../test/clipFixtures";
import { asPlace, type WaveHandle } from "./waveform";
import { beyond, placesOf, sightText } from "./waveSight";
import { wholeOf, type WaveWindow } from "./waveWindow";

const { source } = BREAK;
const SEEN: WaveWindow = { start: 12_000, end: 24_000, frames: 48_000 };

test("the reading says which part is seen, how long the sound is, and how to come back", () => {
  expect(sightText(SEEN, source)).toBe("250 ms〜500 ms だけを表示中 (音の全体は 1 s。「全体」で戻る)");
});

test("the handles and the markers are places of the file", () => {
  const handle: WaveHandle = {
    param: "clip_region_end",
    name: "区間の終点",
    mark: "]",
    kind: "end",
    at: 0.5,
    value: 0.5,
    pull: asPlace,
  };
  expect(placesOf(SEEN, [handle], [{ frame: 6000, beat: 3 }])).toEqual([
    { name: "区間の終点", frame: 24_000 },
    { name: "マーカー 1", frame: 6000 },
  ]);
  // 短い音に差し替えたあとの、終わりより後ろのマーカーには、行けない。
  const past = [48_000, 60_000].map((frame, beat) => ({ frame, beat }));
  expect(placesOf(SEEN, [], past)).toEqual([{ name: "マーカー 1", frame: 48_000 }]);
});

test("what is outside is counted on each side, and the nearest is where the mark leads", () => {
  const places = [0, 1000, 12_000, 24_000, 30_000, 25_000].map((frame) => ({ name: `f${frame}`, frame }));
  expect(beyond(SEEN, places)).toEqual([
    { side: "left", count: 2, nearest: 1000, text: "左の外に 2 つ: f1000、f0" },
    { side: "right", count: 2, nearest: 25_000, text: "右の外に 2 つ: f25000、f30000" },
  ]);
  expect(beyond(wholeOf(48_000), places)).toEqual([]);
  const many = Array.from({ length: 9 }, (_, index) => ({ name: String(index), frame: index }));
  expect(beyond(SEEN, many)).toMatchObject([{ count: 9, text: "左の外に 9 つ: 8、7、6、5 ほか 5 つ" }]);
});
