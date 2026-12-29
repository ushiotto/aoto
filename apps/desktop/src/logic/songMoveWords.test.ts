import { expect, test } from "vitest";
import { clip } from "../test/fixtures";
import { grip, landing, ONE, pull, SONG } from "../test/songGrip";
import { songProject } from "../test/songTracks";
import type { Clip, Project } from "../types";
import type { PlaceHold } from "./songMove";
import { landingWords, losesNothing } from "./songMoveWords";

type Line = NonNullable<Clip["envelopes"]>[number];

const words = (hold: PlaceHold, song: Project = SONG) => {
  const to = landing(hold, song);
  return to && landingWords(song, hold, to);
};

const harmless = (hold: PlaceHold, song: Project) => {
  const to = landing(hold, song);
  return to && losesNothing(song, hold, to);
};

test("the words say what is lost, and nothing when nothing is", () => {
  expect(words(pull(grip(310), { x: 420 }))).toBeNull();
  // 12 拍から始まる 8 拍を、頭へ: 1 は丸ごと、2 は 8 拍まで。
  expect(words(pull(grip(310), { x: 10 }))).toBe("1 つを切る・1 つを消す");
});

test("on another track the lines without a knob there are counted, once the content is there", () => {
  const hold = pull(grip(10), { y: 40, track: 11 });
  expect(words(hold)).toBe("→ T2・1 つを切る・線があれば、先に無いつまみの分は消える");
  const points = [{ beat: 0, value: 0, shape: "linear" as const }];
  const known: Line = { target: { type: "track_mix", param: "volume_db" }, points };
  const lost: Line = { target: { type: "device_param", device: 9999, param: "gain_db" }, points };
  const opened = (...envelopes: Line[]): Project => ({ ...SONG, open: { ...clip({ id: 1 }), envelopes } });
  expect(words(hold, opened(known, lost))).toBe("→ T2・1 つを切る・線 1 本が消える");
  expect(words(hold, opened(known))).toBe("→ T2・1 つを切る");
});

test("a move loses nothing only when it cuts nothing, is not refused and is known to keep every line", () => {
  const free = songProject(ONE, []);
  const across = pull(grip(10, free), { y: 40, track: 11 });
  expect(harmless(pull(grip(310), { x: 420 }), SONG)).toBe(true);
  expect(harmless(pull(grip(310), { x: 10 }), SONG)).toBe(false);
  expect(harmless(pull(grip(10), { y: 70, track: 99 }), SONG)).toBe(false);
  // 中身が届いていなければ、線があるかもしれない。
  expect(harmless(across, free)).toBe(false);
  expect(harmless(across, { ...free, open: clip({ id: 1 }) })).toBe(true);
});

test("a track of another kind is named, with the reason", () => {
  expect(words(pull(grip(10), { y: 70, track: 99 }))).toMatch(/^Voice には置けません: .*オーディオトラック/u);
});
