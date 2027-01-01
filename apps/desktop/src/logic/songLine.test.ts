import { expect, test } from "vitest";
import { playhead, project, track, view } from "../test/fixtures";
import { CUTOFF, PAN, VOLUME } from "../test/laneFixtures";
import { MACRO, song } from "../test/macroLineFixtures";
import { present } from "../test/present";
import { lined } from "../test/songLineRole";
import { laneKey } from "./laneValues";
import { bandsOf, LINE_CLOSED, lineBands, lineChanged, lineView, lineWanted, whyResting } from "./songLine";
import { songRows } from "./songRows";

const LINE = { target: PAN, points: [{ beat: 0, value: 0, shape: "linear" as const }] };
const SONG = lined([LINE]);
const OPEN = { ...LINE_CLOSED, open: true };
const on = (change: Parameters<typeof playhead>[0]) => ({ playhead: playhead({ rolling: true, ...change }) });
const rows = (moving: Parameters<typeof songRows>[1]["moving"] = null, lifted: number[] = []) =>
  songRows(view({ project: SONG }), { tracks: SONG.tracks, moving, lifted: new Set(lifted) }, new Set(), {
    from: 0,
    to: 9,
  });

test("the track is the kept one, or that of the chosen placement, or the first", () => {
  const shown = (line = OPEN, selected: Parameters<typeof lineView>[2] = null) =>
    lineView(SONG, line, selected)?.track.name;
  expect(shown()).toBe("Bass");
  expect(shown(OPEN, { track: 11, clip: 62 })).toBe("Lead");
  expect(shown({ ...OPEN, track: 10 }, { track: 11, clip: 62 })).toBe("Bass");
  expect(shown({ ...OPEN, track: 99 }, { track: 11, clip: 62 })).toBe("Lead");
  expect(shown({ ...OPEN, track: "master" }, { track: 11, clip: 62 })).toBe("Master");
  expect(lineView(project({ tracks: [] }), OPEN, null)?.track.name).toBe("Master");
});

test("each track keeps its own value, and a value that is not there is the volume", () => {
  const line = lineChanged(OPEN, { track: 10, value: laneKey(CUTOFF) });
  expect(lineView(SONG, line, null)?.value.target).toEqual(CUTOFF);
  expect(lineView(SONG, lineChanged(line, { track: 11 }), null)?.value.target).toEqual(VOLUME);
  const bare = { ...SONG, tracks: SONG.tracks.map((own) => ({ ...own, devices: [] })) };
  expect(lineView(bare, line, null)?.value.target).toEqual(VOLUME);
  // どの値に、もう線があるか。
  const drawn = lineView(SONG, OPEN, null)?.groups.flatMap(({ options }) => options.filter((own) => own.drawn));
  expect(drawn?.map(({ target }) => target)).toEqual([PAN]);
});

test("points are wanted only while the panel is on the screen", () => {
  const seen = view({ project: SONG });
  expect(lineWanted(seen, { song: true, line: OPEN, selected: null })).toEqual({ track: 10, target: VOLUME });
  expect(lineWanted(seen, { song: false, line: OPEN, selected: null })).toBeNull();
  expect(lineWanted(seen, { song: true, line: LINE_CLOSED, selected: null })).toBeNull();
  expect(lineWanted(null, { song: true, line: OPEN, selected: null })).toBeNull();
});

test("the bands are where the placements are, and a held one is where it would land", () => {
  expect(bandsOf(rows()[0])).toMatchObject([
    { start: 0, end: 8 },
    { start: 8, end: 16 },
  ]);
  const landing = { track: present(SONG.tracks[0]), places: [{ start: 20, end: 28 }], cuts: [] };
  const held = rows({ start: 20, end: 28, rows: [landing], refusal: null, words: null, row: 0, low: false }, [60]);
  expect(bandsOf(held[0])).toMatchObject([
    { start: 8, end: 16 },
    { start: 20, end: 28 },
  ]);
  const shown = ({ from, to }: { from: number; to: number }) => rows().slice(from, to);
  expect(lineBands(SONG, { ...OPEN, track: 11 }, null, shown)).toMatchObject([{ start: 8, end: 32 }]);
  expect(lineBands(SONG, { ...OPEN, track: 20 }, null, shown)).toEqual([]);
  expect(lineBands(SONG, LINE_CLOSED, null, shown)).toEqual([]);
});

test("a line rests while its track is away from the song, and under a placement with a line of its own", () => {
  const pan = present(lineView(SONG, lineChanged(OPEN, { track: 10, value: laneKey(PAN) }), null));
  expect(whyResting(on({}), pan, 4)).toBeNull();
  expect(whyResting(on({}), pan, 8)).toBe("ここは、配置「Verse」の中の線が先です");
  expect(whyResting(on({}), pan, 16)).toBeNull();
  // 鳴る範囲に点のない線は、何も動かさない。
  const quiet = structuredClone(present(SONG.tracks[0]));
  for (const { clip } of present(quiet.song?.placements)) clip.silent = [PAN];
  expect(whyResting(on({}), { ...pan, track: quiet }, 8)).toBeNull();
  // 止まっていれば、クリップは鳴らない。
  expect(whyResting(on({ rolling: false }), pan, 8)).toBeNull();
  const away = (source: "session" | "song") => on({ sources: [{ track: 10, source, next: null, target: null }] });
  expect(whyResting(away("session"), pan, 4)).toMatch(/^曲から離れています/u);
  expect(whyResting(away("song"), pan, 4)).toBeNull();
  // マスターは、曲から離れず、配置もない。
  const line = [{ at: 0, target: VOLUME, points: 1 }];
  const master = { ...SONG, master: { ...SONG.master, lines: line } };
  const fade = present(lineView(master, { ...OPEN, track: "master" }, null));
  expect(fade.value).toMatchObject({ target: VOLUME, name: "音量" });
  expect(whyResting(away("session"), fade, 8)).toBeNull();
  // 線の無い値には、言うことがない。
  expect(whyResting(away("session"), present(lineView(SONG, OPEN, null)), 4)).toBeNull();
  expect(track().lines).toBeUndefined();
});

test("macros come right after the strip in the list of values, with the mark of a line", () => {
  const shown = lineView(song(MACRO), OPEN, null);
  expect(shown?.groups.slice(0, 2).map(({ label }) => label)).toEqual(["Bass", "ラック 1"]);
  expect(shown?.groups[1]?.options).toMatchObject([{ label: "Push", drawn: true, target: MACRO }]);
});
