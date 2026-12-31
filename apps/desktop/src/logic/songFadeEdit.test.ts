import { expect, test } from "vitest";
import { SCALE } from "../test/songGrip";
import { placement, sound } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import type { PlacementSummary } from "../types";
import { NOTES_DO_NOT_FADE, stepFade, typeFade, type FadeEdit } from "./songFadeEdit";

const OWN = sound(1, 8, 24, [4, 2]);
const SENT = { type: "arrange_fade", track: { id: 10 }, placement: { clip: 1 } };
const step = (edit: FadeEdit, own: PlacementSummary = OWN) => stepFade(1, edit, SCALE)(songProject([own]));

const type = (typed: string) => typeFade({ id: 10 }, OWN, "out", typed);

test("typed beats go to that side; what is no length is not sent", () => {
  expect([type("1.5"), type("0")]).toEqual([
    { ...SENT, fade_in: null, fade_out: 1.5 },
    { ...SENT, fade_in: null, fade_out: 0 },
  ]);
  expect(["", " ", "x", "-1", "Infinity"].map((typed) => type(typed))).toEqual([null, null, null, null, null]);
});

test("a key moves the turn to the next line; the turn of the fade out goes the same way as the arrow", () => {
  expect([step("fade_in_next"), step("fade_in_back")]).toEqual([
    { ...SENT, fade_in: 8, fade_out: null },
    { ...SENT, fade_in: 0, fade_out: null },
  ]);
  expect([step("fade_out_next"), step("fade_out_back")]).toEqual([
    { ...SENT, fade_in: null, fade_out: 0 },
    { ...SENT, fade_in: null, fade_out: 4 },
  ]);
});

test("at the end of the way, on notes, or without the placement there is nothing to send", () => {
  expect([step("fade_in_back", sound(1, 8, 24)), step("fade_out_next", sound(1, 8, 24))]).toEqual([null, null]);
  expect(step("fade_in_next", sound(1, 8, 24, [8, 8]))).toBeNull();
  // 切れ目が出会っていても、キーで、どちらも戻せる。
  expect([step("fade_in_back", sound(1, 8, 24, [8, 8])), step("fade_out_next", sound(1, 8, 24, [8, 8]))]).toEqual([
    { ...SENT, fade_in: 4, fade_out: null },
    { ...SENT, fade_in: null, fade_out: 4 },
  ]);
  expect([step("fade_in_next", placement(1, 8, 24)), step("fade_in_next", sound(2, 8, 24))]).toEqual([null, null]);
});

test("notes say why they do not fade", () => {
  const { refusal, explained } = NOTES_DO_NOT_FADE;
  expect([refusal(songProject([])), explained(songProject([]))]).toEqual([
    "フェードを付けられるのは、音の配置だけです",
    null,
  ]);
});
