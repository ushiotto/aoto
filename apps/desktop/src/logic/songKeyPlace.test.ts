import { expect, test } from "vitest";
import { SCALE } from "../test/songGrip";
import { placement } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import { placeOf, sourceIn, type KeyEdit, type Source } from "./songKeyPlace";

// 線は 4 拍ごと。11 には 4〜8 拍、10 には、線に合ったもの (1: 8〜16 拍) と、合っていない短いもの (2: 21〜22.5 拍)。
const SONG = songProject([placement(1, 8, 16), placement(2, 21, 22.5)], [placement(3, 4, 8)]);
const place = (clip: number, edit: KeyEdit) => {
  const found = sourceIn(SONG, { clip });
  const to = found && placeOf(SONG, found, edit, SCALE);
  return to && [to.track.id, to.start, to.end];
};

test("a copy goes right behind, a step to the line beside, both with the same length", () => {
  expect([place(1, "duplicate"), place(1, "move_back"), place(1, "move_next")]).toEqual([
    [10, 16, 24],
    [10, 4, 12],
    [10, 12, 20],
  ]);
  expect([place(2, "duplicate"), place(2, "move_back"), place(2, "move_next")]).toEqual([
    [10, 22.5, 24],
    [10, 20, 21.5],
    [10, 24, 25.5],
  ]);
});

test("up and down go to the next track that takes it, at the same place, and stop at the ends", () => {
  expect([place(1, "move_down"), place(3, "move_up")]).toEqual([
    [11, 8, 16],
    [10, 4, 8],
  ]);
  // 11 の下は、オーディオトラックだけ。
  expect([place(3, "move_down"), place(1, "move_up")]).toEqual([null, null]);
});

test("an edge goes to the line beside; one line is always left", () => {
  expect([place(1, "start_back"), place(1, "start_next"), place(1, "end_back"), place(1, "end_next")]).toEqual([
    [10, 4, 16],
    [10, 12, 16],
    [10, 8, 12],
    [10, 8, 20],
  ]);
  expect([place(3, "start_next"), place(3, "end_back")]).toEqual([
    [11, 4, 8],
    [11, 4, 8],
  ]);
});

test("one already shorter than a line is not made longer by a key that shortens", () => {
  expect([place(2, "start_next"), place(2, "end_back")]).toEqual([
    [10, 21, 22.5],
    [10, 21, 22.5],
  ]);
  expect([place(2, "start_back"), place(2, "end_next")]).toEqual([
    [10, 20, 22.5],
    [10, 21, 24],
  ]);
});

const found = (source: Source) => sourceIn(SONG, source)?.own.clip.id;
test("what is edited is found by its clip on any track, or by where a copy was put", () => {
  expect([
    found({ clip: 3 }),
    found({ track: 10, start: 21 }),
    found({ track: 11, start: 21 }),
    found({ clip: 9 }),
  ]).toEqual([3, 2, undefined, undefined]);
});
