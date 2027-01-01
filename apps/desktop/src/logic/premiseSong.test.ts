import { expect, test } from "vitest";
import { placement } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import { change } from "../test/songSignature";
import type { Project, SignatureChange } from "../types";
import type { ScreenCommand } from "./action";
import { holdsSong, isSong } from "./premiseSong";
import { removeChange } from "./songSignature";

const SEEN = songProject([placement(1, 0, 4)], [placement(2, 0, 4)], [placement(3, 0, 4)]);
const move = (to: number | null) => {
  const command: ScreenCommand = {
    type: "arrange_move",
    track: { id: 10 },
    placement: { clip: 1 },
    start: 8,
    to_track: to === null ? null : { id: to },
  };
  return command;
};
const holds = (now: Project, to: number | null) => {
  const command = move(to);
  if (!isSong(command)) throw new Error("曲の依頼ではありません");
  return holdsSong(command, { seen: SEEN, now });
};

test("a move is sent only while both songs are as they were seen: nothing is cut that was not shown", () => {
  const cases: [Project, boolean, boolean][] = [
    [SEEN, true, true],
    // ノートだけが変わった。
    [songProject([placement(1, 0, 4, 9)], [placement(2, 0, 4, 9)], []), true, true],
    [songProject([placement(1, 0, 4)], [placement(2, 0, 4), placement(5, 8, 9)], []), true, false],
    [songProject([placement(1, 1, 5)], [placement(2, 0, 4)], []), false, false],
    [songProject([placement(1, 0, 4), placement(5, 8, 9)], [placement(2, 0, 4)], []), false, false],
    [songProject([placement(1, 0, 4)]), true, false],
  ];
  expect(cases.map(([now]) => [holds(now, null), holds(now, 11)])).toEqual(cases.map(([, ...both]) => both));
});

test("a trim needs its song as it was seen; a removal only the placement itself", () => {
  const which = { track: { id: 10 }, placement: { clip: 1 } };
  const both: ScreenCommand[] = [
    { type: "arrange_trim", ...which, start: 0, end: 8 },
    { type: "arrange_remove", ...which },
  ];
  const sent = (now: Project) =>
    both.filter((command) => isSong(command)).map((command) => holdsSong(command, { seen: SEEN, now }));
  expect(sent(SEEN)).toEqual([true, true]);
  expect(sent(songProject([placement(1, 0, 4), placement(5, 6, 9)]))).toEqual([false, true]);
  expect(sent(songProject([placement(5, 0, 4)]))).toEqual([false, false]);
  expect(sent(songProject([], [placement(1, 0, 4)]))).toEqual([false, false]);
});

test("a copy that was confirmed needs its song as it was seen", () => {
  const copies: ScreenCommand[] = [{ type: "arrange_duplicate", track: { id: 10 }, placement: { clip: 1 }, at: null }];
  const sent = (now: Project) =>
    copies.filter((command) => isSong(command)).map((command) => holdsSong(command, { seen: SEEN, now }));
  expect(sent(SEEN)).toEqual([true]);
  expect(sent(songProject([placement(1, 0, 4), placement(5, 6, 9)]))).toEqual([false]);
});

test("an offset needs its placement on its track, starting where it was seen to start", () => {
  const offsets: ScreenCommand[] = [{ type: "arrange_offset", track: { id: 10 }, placement: { clip: 1 }, beats: 2 }];
  const sent = (now: Project) =>
    offsets.filter((command) => isSong(command)).map((command) => holdsSong(command, { seen: SEEN, now }));
  const shifted = songProject([{ ...placement(1, 0, 4), offset: 1 }]);
  expect(
    [SEEN, songProject([placement(1, 8, 12)]), shifted, songProject([]), songProject([], [placement(1, 0, 4)])].map(
      (now) => sent(now),
    ),
  ).toEqual([[true], [true], [false], [false], [false]]);
});

test("a fade needs its placement on its track, as long and faded as it was seen", () => {
  const fade: ScreenCommand = {
    type: "arrange_fade",
    track: { id: 10 },
    placement: { clip: 1 },
    fade_in: 2,
    fade_out: null,
  };
  const sent = (now: Project) =>
    [fade].filter((command) => isSong(command)).map((command) => holdsSong(command, { seen: SEEN, now }));
  const own = placement(1, 0, 4);
  const songs = [
    SEEN,
    songProject([placement(1, 8, 12)]),
    songProject([placement(1, 0, 3)]),
    songProject([{ ...own, fade_in: 1 }]),
    songProject([{ ...own, fade_out: 1 }]),
    songProject([]),
    songProject([], [own]),
  ];
  expect(songs.map((now) => sent(now))).toEqual([[true], [true], [false], [false], [false], [false], [false]]);
});

test("several at once need every song as it was seen; a removal by name only what it removes", () => {
  const named = [{ clip: 1 }, { clip: 2 }];
  const several: ScreenCommand[] = [
    { type: "placements_move", placements: named, beats: 4, tracks: 1 },
    { type: "placements_copy", placements: "all", beats: 4, tracks: 0 },
    { type: "placements_remove", placements: "all" },
    { type: "placements_remove", placements: named },
  ];
  const sent = (now: Project) =>
    several.filter((command) => isSong(command)).map((command) => holdsSong(command, { seen: SEEN, now }));
  const [first, second, third] = [placement(1, 0, 4), placement(2, 0, 4), placement(3, 0, 4)];
  expect(sent(SEEN)).toEqual([true, true, true, true]);
  // 選んでいないトラックに増えた・動いただけでも、見せたもののほかを切るかもしれない。
  expect(sent(songProject([first], [second], [third, placement(5, 8, 9)]))).toEqual([false, false, false, true]);
  expect(sent(songProject([first], [second], []))).toEqual([false, false, false, true]);
  expect(sent(songProject([first], [], [third]))).toEqual([false, false, false, false]);
  // トラックが増えた・入れ替わった。
  expect(sent({ ...SEEN, tracks: SEEN.tracks.slice(0, 2) })).toEqual([false, false, false, true]);
  expect(sent({ ...SEEN, tracks: SEEN.tracks.toReversed() })).toEqual([false, false, false, true]);
});

test("time needs the loop it was read from, and to delete it the song and its lines as they were", () => {
  const insert: ScreenCommand = { type: "arrange_insert_time", at: 0, length: 4 };
  const remove: ScreenCommand = { type: "arrange_delete_time", start: 0, end: 4 };
  const { loop } = SEEN.transport;
  const target = { type: "track_mix", param: "volume_db" } as const;
  const songs: Project[] = [
    { ...SEEN },
    { ...SEEN, transport: { ...SEEN.transport, loop: { ...loop, end: loop.end + 4 } } },
    songProject([placement(1, 0, 3)], [placement(2, 0, 4)], [placement(3, 0, 4)]),
    { ...SEEN, master: { ...SEEN.master, lines: [{ at: 1, target, points: 1 }] } },
  ];
  const held = (own: ScreenCommand) =>
    songs.map((now) => [own].filter((one) => isSong(one)).map((one) => holdsSong(one, { seen: SEEN, now }))[0]);
  expect(held(insert)).toEqual([true, false, true, true]);
  expect(held(remove)).toEqual([true, false, false, false]);
});

const at = (...signatures: SignatureChange[]): Project => ({ ...SEEN, signatures });

test("a change of the signature is touched only while it is as it was seen, and nothing else came to its new place", () => {
  const seen = at(change(8, 3));
  const commands: ScreenCommand[] = [removeChange(8), { type: "signature_change_move", from: 8, to: 12 }];
  const sent = (now: Project) =>
    commands.filter((command) => isSong(command)).map((command) => holdsSong(command, { seen, now }));
  expect(sent(at(change(8, 3), change(20, 5)))).toEqual([true, true]);
  expect(sent(at(change(8, 5)))).toEqual([false, false]);
  expect(sent(at())).toEqual([false, false]);
  expect(sent(at(change(8, 3), change(12, 5)))).toEqual([true, false]);
});

test("a range is not taken out of a song whose changes became others", () => {
  const command: ScreenCommand = { type: "arrange_delete_time", start: 0, end: 4 };
  const seen = at(change(8, 3));
  const sent = (now: Project) => [command].filter((one) => isSong(one)).map((one) => holdsSong(one, { seen, now }));
  expect([sent(at(change(8, 3))), sent(SEEN), sent(at(change(9, 3)))]).toEqual([[true], [false], [false]]);
  // テンポの変化も同じ。
  const paced = (tempos: NonNullable<Project["tempos"]>) => sent({ ...seen, tempos });
  expect([paced([]), paced([{ at: 2, bpm: 90 }])]).toEqual([[true], [false]]);
});

test("a change of the tempo is touched only while they are all as they were seen", () => {
  const seen = { ...SEEN, tempos: [{ at: 8, bpm: 90 }] };
  const command: ScreenCommand = { type: "tempo_change_move", from: 8, to: 12 };
  const sent = (now: Project) => [command].filter((one) => isSong(one)).map((one) => holdsSong(one, { seen, now }));
  expect([sent({ ...seen, tempos: [{ at: 8, bpm: 90 }] }), sent(SEEN)]).toEqual([[true], [false]]);
  expect(sent({ ...seen, tempos: [{ at: 8, bpm: 91 }] })).toEqual([false]);
});
