import { expect, test } from "vitest";
import { tick } from "../test/closeHarness";
import { clip, note, project, track, view } from "../test/fixtures";
import { createSentSongs, summarize, windowed } from "../test/summary";
import type { View } from "../types";
import { createArrival } from "./arrival";
import type { SentOutcome } from "./refusal";

const RIFF = clip({ id: 50, notes: [note({ id: 101 })] });
const { song: _, ...LEAD } = track({ clips: [] });
const PLACED = { start: 0, end: 4, offset: 0, clip: clip({ id: 60 }) };
const at = (sequence: string): View =>
  windowed(
    view({
      sequence,
      project: summarize({ ...project({ tracks: [] }), tracks: [{ ...LEAD, clips: [RIFF], song: [PLACED] }] }, null),
    }),
    null,
  );

test("whatever arrives gets the song and the open clip it does not carry, and a missing song is read once", async () => {
  const songs = createSentSongs();
  const asked: string[] = [];
  const drawn: View[] = [];
  const arrival = createArrival({
    execute: (request) => {
      asked.push(request.op);
      return Promise.resolve(songs.answer({ ok: true, view: at("9") }, request.op === "show"));
    },
    readClip: () => Promise.resolve<SentOutcome>({ ok: true, view: songs.send(windowed(at("5"), 50)) }),
    after: () => () => {},
    opened: (own) => {
      drawn.push(own);
    },
    unread: () => {},
  });
  // 並びの入った表示は、届かなかった。
  songs.send(at("1"));
  const first = arrival.seen(songs.send(at("2")));
  expect(first.project.tracks[0]?.song?.placements).toBeNull();
  arrival.openClip.want(first, { track: LEAD.id, scene: 1 });
  await tick();
  expect(asked).toEqual(["show"]);
  const last = drawn.at(-1);
  expect(last?.project.tracks[0]?.song?.placements?.length).toBe(1);
  // どちらも、もう付いてこない。
  await expect(arrival.execute({ op: "audio_restart" })).resolves.toMatchObject({
    ok: true,
    view: { project: { open: { id: 50 }, tracks: [{ song: { placements: [{ clip: { id: 60 } }] } }] } },
  });
  expect(asked).toEqual(["show", "audio_restart"]);
});
