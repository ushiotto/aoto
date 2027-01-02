import { expect, test } from "vitest";
import { tick } from "../test/closeHarness";
import { clip, note, project, track, view } from "../test/fixtures";
import { present } from "../test/present";
import { createSentLists, summarize, windowed } from "../test/summary";
import { createOpenedLines, lineOf } from "../test/linesSent";
import type { View } from "../types";
import { createArrival } from "./arrival";
import type { SentOutcome } from "./refusal";

const RIFF = clip({ id: 50, notes: [note({ id: 101 })] });
const { song: _, ...LEAD } = track({ clips: [] });
const PLACED = { start: 0, end: 4, offset: 0, fade_in: 0, fade_out: 0, clip: clip({ id: 60 }) };
const at = (sequence: string): View =>
  windowed(
    view({
      sequence,
      project: summarize({ ...project({ tracks: [] }), tracks: [{ ...LEAD, clips: [RIFF], song: [PLACED] }] }, null),
    }),
    null,
  );

test("whatever arrives gets the song and the open clip it does not carry, and a missing song is read once", async () => {
  const songs = createSentLists();
  const asked: string[] = [];
  const drawn: View[] = [];
  const arrival = createArrival({
    execute: (request) => {
      asked.push(request.op);
      return Promise.resolve(songs.answer({ ok: true, view: at("9") }, request.op === "show"));
    },
    readClip: () => Promise.resolve<SentOutcome>({ ok: true, view: songs.send(windowed(at("5"), 50)) }),
    readLine: () => Promise.reject(new Error("no line is open")),
    after: () => () => {},
    opened: (own) => {
      drawn.push(own);
    },
    unread: () => {},
    unreadLine: () => {},
  });
  // 並びの入った表示は、届かなかった。
  songs.send(at("1"));
  const first = arrival.seen(songs.send(at("2")));
  expect(first.project.tracks[0]?.song?.list).toBeNull();
  arrival.openClip.want(first, { track: LEAD.id, scene: 1 });
  await tick();
  expect(asked).toEqual(["show"]);
  const last = drawn.at(-1);
  expect(last?.project.tracks[0]?.song?.list?.length).toBe(1);
  // スロットが分かるまで、どのクリップかは分からない。分かれば、画面がもう 1 度頼む。
  arrival.openClip.want(present(last), { track: LEAD.id, scene: 1 });
  await tick();
  // どちらも、もう付いてこない。
  await expect(arrival.execute({ op: "audio_restart" })).resolves.toMatchObject({
    ok: true,
    view: { project: { open: { id: 50 }, tracks: [{ song: { list: [{ clip: { id: 60 } }] } }] } },
  });
  expect(asked).toEqual(["show", "audio_restart"]);
});

/** 開いているクリップと、開いている線の点の数と、曲の配置の数。 */
const wholeIn = ({ project: { open: clipOpen, open_line: lineOpen, tracks } }: View) => [
  clipOpen?.id,
  lineOpen?.line.points.length,
  tracks[0]?.song?.list?.length,
];

test("an open clip and an open line are both whole, whichever of them was read and whatever arrives", async () => {
  const target = { type: "track_mix" as const, param: "pan" as const };
  const lines = [lineOf({ target, points: [{ beat: 0, value: 0, shape: "linear" }] })];
  const state = (sequence: string): View => {
    const own = at(sequence);
    const [lead = track()] = own.project.tracks;
    return { ...own, project: { ...own.project, tracks: [{ ...lead, lines }] } };
  };
  const songs = createSentLists();
  const role = createOpenedLines();
  const drawn: View[] = [];
  const reads: string[] = [];
  const arrival = createArrival({
    execute: () => Promise.resolve(songs.answer({ ok: true, view: state("11") }, true)),
    readClip: ({ op }) => {
      reads.push(op);
      return Promise.resolve<SentOutcome>({ ok: true, view: songs.send(windowed(state("6"), 50)) });
    },
    readLine: ({ op, track: own }) => {
      reads.push(`${op} ${JSON.stringify(own)}`);
      return Promise.resolve(songs.answer(role.read(state("7"), { track: LEAD.id, target })));
    },
    after: () => () => {},
    opened: (own) => {
      drawn.push(own);
    },
    unread: () => {},
    unreadLine: () => {},
  });
  const slot = { track: LEAD.id, scene: 1 };
  const first = arrival.seen(songs.send(state("1")));
  arrival.openLine.want(first, { track: LEAD.id, target });
  await tick();
  arrival.openClip.want(first, slot);
  await tick();
  // 線を読み直した答えにも、クリップの中身が入る。
  arrival.openLine.want(null, null);
  arrival.openLine.want(first, { track: LEAD.id, target });
  await tick();
  expect(drawn.map((own) => wholeIn(own))).toEqual([
    [undefined, 1, 1],
    [50, 1, 1],
    [50, 1, 1],
  ]);
  expect(reads).toEqual(['line_detail {"id":10}', "clip_detail", 'line_detail {"id":10}']);
  expect(wholeIn(arrival.seen(songs.send(state("8"))))).toEqual([50, 1, 1]);
  // 並びを持っていない表示が届くと、曲を読み直す。その答えにも、両方が入る。
  const changed = songs.send(state("10"));
  const [lead = LEAD] = changed.project.tracks;
  arrival.seen({
    ...changed,
    project: { ...changed.project, tracks: [{ ...lead, clips: { at: 99 }, song: { at: 99 } }] },
  });
  await tick();
  expect(drawn.at(-1)?.sequence).toBe("11");
  expect(drawn.map((own) => wholeIn(own)).at(-1)).toEqual([50, 1, 1]);
});

test("a refusal, also that of a job, gets the names of the newest view", async () => {
  const refusal = { kind: "rejected", message: "m", why: { name: "no_such_track", of: { id: LEAD.id } } } as const;
  const arrival = createArrival({
    execute: () => Promise.resolve<SentOutcome>({ ok: false, refusal }),
    readClip: () => Promise.reject(new Error("no clip is open")),
    readLine: () => Promise.reject(new Error("no line is open")),
    after: () => () => {},
    opened: () => {},
    unread: () => {},
    unreadLine: () => {},
  });
  const ask = () => arrival.execute({ op: "audio_restart" });
  // まだ何も届いていなければ、名前も分からない。英語の文のまま。
  await expect(ask()).resolves.toEqual({ ok: false, refusal });
  const named = (name: string, sequence: string) => {
    const now = at(sequence);
    const songs = createSentLists();
    const tracks = now.project.tracks.map((own) => Object.assign(own, { name }));
    arrival.seen(songs.send({ ...now, project: { ...now.project, tracks } }));
  };
  named("New", "3");
  // 遅れて届いた、古い表示の名前は使わない。
  named("Old", "2");
  await expect(ask()).resolves.toEqual({ ok: false, refusal: { ...refusal, said: "「New」は、もうありません" } });
  const request = { op: "audio_restart" } as const;
  expect(arrival.ended({ id: "1", request, refusal }).refusal?.said).toBe("「New」は、もうありません");
});
