import { expect, test } from "vitest";
import { SCALE } from "../test/songGrip";
import { placement, sound } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import type { PlacementSummary } from "../types";
import { drawingOf } from "./songBlocks";
import {
  droppedFade,
  FADE_GRAB,
  FADED,
  faded,
  fadesText,
  fadingOf,
  gripFade,
  gripsOf,
  liveFade,
  pullFade,
  slopesOf,
  type FadeHold,
} from "./songFade";

// 1 拍 25 px、線は小節ごと (100 px)。配置は 200 px から 600 px まで。
const OWN = sound(1, 8, 24, [4, 2]);
const songOf = (own: PlacementSummary = OWN) => songProject([own]);
const gripIn = (own: PlacementSummary, x: number, down = 3, scale = SCALE) =>
  songOf(own)
    .tracks.slice(0, 1)
    .map((home) => gripFade(home, { x, down }, scale))[0] ?? null;
const grip = (x: number, own: PlacementSummary = OWN): FadeHold => {
  const hold = gripIn(own, x);
  if (hold === null) throw new Error("掴めませんでした");
  return hold;
};
const pull = (hold: FadeHold, x: number, fine = false) => pullFade(hold, { x, fine, low: false }, SCALE);
const words = (hold: FadeHold) => fadingOf(songOf(), hold)?.words;
const px = (beat: number) => beat * 25;
const gripsAt = (own: PlacementSummary, start: number) => {
  const seen = { start, end: start + 32 };
  return drawingOf([own], seen, 800).named.flatMap((block) => gripsOf(block, (beat) => (beat - start) * 25));
};

test("the turn of a fade is taken near the top edge, and nowhere else", () => {
  expect([gripIn(OWN, 300)?.side, gripIn(OWN, 550)?.side]).toEqual(["in", "out"]);
  expect([gripIn(OWN, 300 + FADE_GRAB.near), gripIn(OWN, 301 + FADE_GRAB.near)].map((hold) => hold !== null)).toEqual([
    true,
    false,
  ]);
  expect([0, FADE_GRAB.height - 1, FADE_GRAB.height, -1].map((down) => gripIn(OWN, 300, down) !== null)).toEqual([
    true,
    true,
    false,
    false,
  ]);
});

test("without fades the corners are taken; notes and narrow placements are not", () => {
  const plain = sound(1, 8, 24);
  expect([gripIn(plain, 202)?.side, gripIn(plain, 598)?.side]).toEqual(["in", "out"]);
  expect(gripIn(placement(1, 8, 24), 202)).toBeNull();
  expect([gripIn(sound(1, 8, 8.9), 202), gripIn(sound(1, 8, 9), 202)?.side]).toEqual([null, "in"]);
});

test("two turns at one place: the side pressed decides", () => {
  const full = sound(1, 8, 24, [8, 8]);
  expect([gripIn(full, 398)?.side, gripIn(full, 402)?.side]).toEqual(["in", "out"]);
});

test("where the turns meet, each fade is taken from its own half and shrinks away from there", () => {
  const full = sound(1, 8, 24, [8, 8]);
  expect([pull(grip(398, full), 298).to, pull(grip(402, full), 502).to]).toEqual([
    { clip: 1, in: 4, out: 8 },
    { clip: 1, in: 8, out: 4 },
  ]);
  // 片方だけで配置いっぱいなら、2 つは配置の角で重なる。動けるほうを掴む。
  expect([gripIn(sound(1, 8, 24, [16, 0]), 599)?.side, gripIn(sound(1, 8, 24, [0, 16]), 200)?.side]).toEqual([
    "in",
    "out",
  ]);
});

test("a turn out of sight is not taken", () => {
  const scale = { ...SCALE, seen: { start: 12.1, end: 44.1 } };
  expect(gripIn(OWN, 1, 3, scale)).toBeNull();
});

test("a small move is still a press; a pull goes to the lines, and with Command to the beats", () => {
  expect(pull(grip(300), 302).to).toBeNull();
  expect(pull(grip(300), 390).to).toEqual({ clip: 1, in: 8, out: 2 });
  expect(pull(grip(300), 330, true).to).toEqual({ clip: 1, in: 5, out: 2 });
  expect(pull(grip(550), 480, true).to).toEqual({ clip: 1, in: 4, out: 5 });
});

test("a fade never leaves the placement and never meets the other", () => {
  expect([faded(OWN, "in", 100), faded(OWN, "in", 0), faded(OWN, "out", 0), faded(OWN, "out", 100)]).toEqual([
    { clip: 1, in: 14, out: 2 },
    { clip: 1, in: 0, out: 2 },
    { clip: 1, in: 4, out: 12 },
    { clip: 1, in: 4, out: 0 },
  ]);
});

test("the drop sends the side that was pulled only, and nothing when nothing changed", () => {
  const sent = { type: "arrange_fade", track: { id: 10 }, placement: { clip: 1 } };
  expect(droppedFade(pull(grip(300), 390))?.alone).toEqual({ ...sent, fade_in: 8, fade_out: null });
  expect(droppedFade(pull(grip(550), 480, true))?.alone).toEqual({ ...sent, fade_in: null, fade_out: 5 });
  expect([droppedFade(grip(300)), droppedFade(pull(pull(grip(300), 390), 300))]).toEqual([null, null]);
});

test("a hold ends when the placement or its fades change under it", () => {
  const hold = grip(300);
  expect(liveFade(hold, songOf().tracks)).toBe(hold);
  const others = [sound(1, 8, 25, [4, 2]), sound(1, 8, 24, [3, 2]), sound(1, 8, 24, [4, 1]), sound(2, 8, 24, [4, 2])];
  expect(others.map((own) => liveFade(hold, songOf(own).tracks))).toEqual([null, null, null, null]);
});

test("the fades are laid over that one placement, and read back", () => {
  const { tracks } = songProject([OWN, sound(2, 24, 32)], [sound(3, 0, 8)]);
  const spot = { clip: 1, in: 1, out: 0 };
  const after = FADED.put(tracks, spot);
  expect([FADED.own(tracks, spot), FADED.own(after, spot), FADED.own(tracks, { ...spot, clip: 9 })]).toEqual([
    { clip: 1, in: 4, out: 2 },
    spot,
    undefined,
  ]);
  expect(after[0]?.song?.placements?.[1]).toBe(tracks[0]?.song?.placements?.[1]);
  expect(after[1]).toBe(tracks[1]);
});

test("the words say which side and how long", () => {
  expect(fadesText(OWN)).toBe("入りのフェード 4 拍、終わりのフェード 2 拍");
  expect([fadesText(sound(1, 0, 8, [0, 0.33333])), fadesText(sound(1, 0, 8))]).toEqual([
    "終わりのフェード 0.333 拍",
    null,
  ]);
  expect([words(grip(300)), words(pull(grip(300), 390)), words(pull(grip(300), 0))]).toEqual([
    undefined,
    "入りのフェード 8 拍",
    "入りのフェード なし",
  ]);
});

test("the slopes go from the corners to the turns", () => {
  expect(slopesOf(OWN, px, 20)).toBe("M200.0 20L300.0 0M600.0 20L550.0 0");
  expect([slopesOf(sound(1, 8, 24), px, 20), slopesOf(sound(1, 8, 24, [0, 2]), px, 20)]).toEqual([
    "",
    "M600.0 20L550.0 0",
  ]);
});

test("the hints stand on the turns in sight, for sounds only", () => {
  expect(gripsAt(OWN, 0)).toEqual([
    { side: "in", left: 100 },
    { side: "out", left: 350 },
  ]);
  expect(gripsAt(OWN, 13).map(({ side }) => side)).toEqual(["out"]);
  expect(gripsAt(placement(1, 8, 24), 0)).toEqual([]);
});
