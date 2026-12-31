// 前提 1 つずつ。依頼の種類ごとの組み合わせは premise.test.ts と clipPremise.test.ts が確かめる。
import { expect, test } from "vitest";
import { audioClip, BREAK, loops } from "../test/clipFixtures";
import { bus, clip, note, project, track } from "../test/fixtures";
import { opening } from "../test/summary";
import {
  holdsLine,
  members,
  noteThere,
  onlySeenNotes,
  sameClip,
  sameClipSound,
  sameSend,
  trackIn,
} from "./premiseParts";

const at = { track: { id: 90 }, scene: { clip: 51 } };
const songOf = (...ids: number[]) =>
  project({ tracks: [track({ clips: [clip({ id: 50, notes: ids.map((id) => note({ id })) })] })] });

test("a slot that is gone is not the same as an empty one", () => {
  const empty = project({ tracks: [loops([null, null])] });
  const slot = { track: { id: 90 }, scene: { id: 2 } };
  expect(sameClip(slot, { seen: empty, now: empty })).toBe(true);
  expect(sameClip(slot, { seen: empty, now: project({ tracks: [] }) })).toBe(false);
});

test("a clip without its file never counts as the same sound", () => {
  const whole = project({ tracks: [loops([audioClip({ id: 51 }), null])], assets: [BREAK] });
  const bare = { ...whole, assets: [] };
  expect(sameClipSound(at, { seen: whole, now: whole })).toBe(true);
  expect(sameClipSound(at, { seen: bare, now: bare })).toBe(false);
  // オーディオクリップには、指せるノートがない。
  expect(noteThere({ ...at, note: { id: 1 } }, { seen: whole, now: whole })).toBe(false);
});

test("a note counts only when it was seen and is still there, and all notes go only when all were seen", () => {
  const riff = { track: { id: 10 }, scene: { clip: 50 } };
  const own = { ...riff, note: { id: 1 } };
  const without = opening(songOf(1), null);
  expect(noteThere(own, { seen: songOf(1), now: songOf(1, 2) })).toBe(true);
  expect(noteThere(own, { seen: songOf(1), now: songOf(2) })).toBe(false);
  expect(noteThere(own, { seen: songOf(2), now: songOf(1) })).toBe(false);
  expect(onlySeenNotes(riff, { seen: songOf(1, 2), now: songOf(1) })).toBe(true);
  expect(onlySeenNotes(riff, { seen: songOf(1), now: songOf(1, 2) })).toBe(false);
  // 中身を持っていなければ、見ていたものだけだとは言えない。
  expect(onlySeenNotes(riff, { seen: songOf(1), now: without })).toBe(false);
  expect(onlySeenNotes(riff, { seen: without, now: songOf() })).toBe(false);
});

test("a send that was not there must still not be there", () => {
  const send = { to: 20, level_db: -6, pre: false };
  const without = project({ tracks: [track(), bus("return")] });
  const having = project({ tracks: [track({ sends: [send] }), bus("return")] });
  const pair = { track: { id: 10 }, to: { id: 20 } };
  expect(sameSend(pair, { seen: without, now: without })).toBe(true);
  expect(sameSend(pair, { seen: having, now: having })).toBe(true);
  expect(sameSend(pair, { seen: without, now: having })).toBe(false);
  expect(sameSend(pair, { seen: having, now: without })).toBe(false);
});

test("tracks are found by their ID", () => {
  const song = project({ tracks: [track(), bus("return")] });
  expect(trackIn(song, { id: 20 })?.role).toBe("return");
  expect(trackIn(song, { id: 1 })).toBeUndefined();
  expect(members(song, { id: 10 })).toBe(members(song, { id: 20 }));
});

test("an LFO is found by its ID on its own track", () => {
  const lfo = { id: 30, shape: "sine" as const, rate: { beats: 4 }, phase: 0, seed: 1, targets: [] };
  const seen = project({ tracks: [{ ...track(), lfos: [lfo] }, bus("return")] });
  const remove = { type: "lfo_remove", track: { id: 10 }, lfo: { id: 30 } } as const;
  expect(holdsLine(remove, { seen, now: seen })).toBe(true);
  expect(holdsLine(remove, { seen, now: project({ tracks: [track()] }) })).toBe(false);
  expect(holdsLine({ ...remove, track: { id: 20 } }, { seen, now: seen })).toBe(false);
  const add = { type: "lfo_add", track: { id: 10 }, shape: "sine", rate: { hz: 1 } } as const;
  expect(holdsLine(add, { seen, now: seen })).toBe(true);
  expect(holdsLine(add, { seen, now: project({ tracks: [] }) })).toBe(false);
  // マスターは消えないので、足すのはいつでもできる。LFO は、マスターのものだけを見る。
  const swayed = project({ tracks: [], master: { volume_db: 0, devices: [], lfos: [lfo] } });
  expect(holdsLine({ ...add, track: "master" }, { seen, now: project({ tracks: [] }) })).toBe(true);
  expect(holdsLine({ ...remove, track: "master" }, { seen: swayed, now: swayed })).toBe(true);
  expect(holdsLine({ ...remove, track: "master" }, { seen: swayed, now: seen })).toBe(false);
  expect(holdsLine(remove, { seen: swayed, now: swayed })).toBe(false);
});

test("a line along the song holds while the points that were seen are the points of now", () => {
  const target = { type: "track_mix", param: "pan" } as const;
  const line = { track: { id: 90 }, scene: "song", target } as const;
  /** トラック 90 の、パンの線の点が `values` の曲。`of` は、点が画面にあるトラック。 */
  const songWith = (values: number[], of = 90) => ({
    ...project({
      tracks: [{ ...track({ clips: [] }), id: 90, lines: [{ at: 0, target, points: values.length }] }],
    }),
    open_line: {
      track: of,
      line: { target, points: values.map((value, beat) => ({ beat, value, shape: "linear" as const })) },
    },
  });
  const bare = project({ tracks: [{ ...track({ clips: [] }), id: 90 }] });
  const seen = songWith([0, 1]);
  const clear = { type: "envelope_clear", ...line } as const;
  expect(holdsLine(clear, { seen, now: songWith([0, 1]) })).toBe(true);
  expect(holdsLine(clear, { seen: bare, now: bare })).toBe(true);
  // 変わった・消えた・点が画面に無い (別のトラックの線が開いている)・トラックが無い。
  for (const now of [songWith([0, 0.5]), bare, songWith([0, 1], 91), project({ tracks: [] })]) {
    expect(holdsLine(clear, { seen, now })).toBe(false);
  }
  // 点を 1 つ置くのは、その拍が見ていたままなら足りる。
  const put = (beat: number) =>
    ({ type: "envelope_set_point", ...line, point: { beat, value: 0.2, shape: "linear" } }) as const;
  expect(holdsLine(put(0), { seen, now: songWith([0, 0.5]) })).toBe(true);
  expect(holdsLine(put(1), { seen, now: songWith([0, 0.5]) })).toBe(false);
  // マスターの線も、同じように見る。
  const master = (values: number[]) => {
    const { tracks: _, open_line: open, ...rest } = songWith(values);
    const lines = [{ at: 0, target, points: values.length }];
    return { ...rest, tracks: [], master: { ...rest.master, lines }, open_line: { ...open, track: "master" as const } };
  };
  const wipe = { ...clear, track: "master" } as const;
  expect(holdsLine(wipe, { seen: master([0, 1]), now: master([0, 1]) })).toBe(true);
  for (const now of [master([0, 0.5]), seen]) expect(holdsLine(wipe, { seen: master([0, 1]), now })).toBe(false);
});
