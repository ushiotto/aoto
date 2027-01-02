import { expect, test } from "vitest";
import { project, track } from "../test/fixtures";
import { withHeardAt } from "./stepped";

const song = project({ tracks: [track(), track({ id: 11 })] });
const [bass, drums] = song.tracks;

test("the heard value is laid over its own place, and over nothing else", () => {
  const loud = withHeardAt(song, { type: "track_mix", track: { id: 10 }, param: "volume_db" }, -20);
  expect(loud.tracks).toEqual([{ ...bass, strip: { ...bass?.strip, volume_db: -20 } }, drums]);
  expect(loud.master).toBe(song.master);

  const whole = withHeardAt(song, { type: "master_volume" }, -3);
  expect([whole.master.volume_db, whole.tracks]).toEqual([-3, song.tracks]);

  const at = { type: "device_param", track: { id: 10 }, device: { id: 1002 }, param: "drive_db" } as const;
  const driven = withHeardAt(song, at, 7).tracks.flatMap(({ devices }) => devices);
  expect(driven.filter(({ id }) => id === 1002)).toMatchObject([{ drive_db: 7 }]);
  const before = song.tracks.flatMap(({ devices }) => devices);
  expect(driven.filter(({ id }) => id !== 1002)).toEqual(before.filter(({ id }) => id !== 1002));
});

test("the long decimals of a line do not reach the command", () => {
  expect(withHeardAt(song, { type: "master_volume" }, -5.271_234).master.volume_db).toBe(-5.27);
});
