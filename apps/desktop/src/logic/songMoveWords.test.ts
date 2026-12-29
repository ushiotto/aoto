import { expect, test } from "vitest";
import { grip, landing, ONE, pull, SONG, TWO } from "../test/songGrip";
import { songProject } from "../test/songTracks";
import type { PlacementSummary, Project } from "../types";
import type { PlaceHold } from "./songMove";
import { landingWords, losesNothing } from "./songMoveWords";

const words = (hold: PlaceHold, song: Project = SONG) => {
  const to = landing(hold, song);
  return to && landingWords(hold, to);
};

const harmless = (hold: PlaceHold, song: Project) => {
  const to = landing(hold, song);
  return to && losesNothing(hold, to);
};

test("the words say what is lost, and nothing when nothing is", () => {
  expect(words(pull(grip(310), { x: 420 }))).toBeNull();
  // 12 拍から始まる 8 拍を、頭へ: 1 は丸ごと、2 は 8 拍まで。
  expect(words(pull(grip(310), { x: 10 }))).toBe("1 つを切る・1 つを消す");
});

type Target = NonNullable<PlacementSummary["clip"]["lines"]>[number];
const KNOWN: Target = { type: "track_mix", param: "volume_db" };
const GONE: Target = { type: "device_param", device: 9999, param: "gain_db" };
/** はじめの配置に、`lines` のある曲。 */
const lined = (second: PlacementSummary[], ...lines: Target[]): Project => {
  const [first, ...others] = structuredClone(ONE);
  Object.assign(first?.clip ?? {}, { lines });
  return songProject(
    [first, ...others].flatMap((own) => own ?? []),
    second,
  );
};
const said = (...lines: Target[]) => {
  const song = lined(TWO, ...lines);
  return words(pull(grip(10, song), { y: 40, track: 11 }), song);
};

test("on another track the lines without a knob there are counted, and no other", () => {
  expect(said()).toBe("→ T2・1 つを切る");
  expect(said(KNOWN, GONE)).toBe("→ T2・1 つを切る・線 1 本が消える");
  expect(said(KNOWN)).toBe("→ T2・1 つを切る");
});

test("a move loses nothing only when it cuts nothing, is not refused and keeps every line", () => {
  const across = (song: Project) => harmless(pull(grip(10, song), { y: 40, track: 11 }), song);
  expect(harmless(pull(grip(310), { x: 420 }), SONG)).toBe(true);
  expect(harmless(pull(grip(310), { x: 10 }), SONG)).toBe(false);
  expect(harmless(pull(grip(10), { y: 70, track: 99 }), SONG)).toBe(false);
  expect([across(lined([], KNOWN)), across(lined([], KNOWN, GONE))]).toEqual([true, false]);
});

test("a track of another kind is named, with the reason", () => {
  expect(words(pull(grip(10), { y: 70, track: 99 }))).toMatch(/^Voice には置けません: .*オーディオトラック/u);
});
