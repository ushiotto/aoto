import { expect, test } from "vitest";
import { CUTOFF, lfo, lfoSong, lfoTrack } from "../test/lfoFixtures";
import { chipsOf, targetGroups } from "./lfoTargets";
import { lineHostsOf } from "./lineHost";

const song = lfoSong();
/** 札ごとの、聞こえない理由。 */
const chips = (change: object) =>
  chipsOf(lfoSong([lfo()], change), lfoTrack([lfo()], change), lfo()).map(({ idle }) => idle);

test("only the values of the track that a line can move are offered, and those it moves already are marked", () => {
  const options = targetGroups(song, lfoTrack(), lfo()).flatMap((group) => group.options);
  const keys = options.map(({ key }) => key);
  expect(keys).toContain("send_level/id:20");
  expect(keys.filter((key) => /filter$|distortion|instrument/u.test(key))).toEqual([]);
  expect(options.filter(({ moved }) => moved).map(({ map }) => map)).toEqual([
    "track_mix/id:10/pan",
    "device_param/id:10/id:1004/cutoff_hz",
  ]);
});

test("the master offers its volume and its devices, under the names of their parts, and nothing of a track", () => {
  const devices = lfoTrack().devices.filter(({ id }) => id === CUTOFF.device);
  const project = { ...song, master: { ...song.master, devices } };
  const master = lineHostsOf(project).filter(({ id }) => id === "master");
  const groups = master.flatMap((host) => targetGroups(project, host, lfo({ targets: [] })));
  expect(groups.map(({ label }) => label)).toEqual(["Master", "1 Filter"]);
  expect(groups.flatMap(({ options }) => options.map(({ map }) => map))).toEqual([
    "master_volume",
    "device_param/master/id:1004/cutoff_hz",
    "device_param/master/id:1004/resonance",
  ]);
});

test("a chip says why its target is not heard", () => {
  expect(chips({})).toEqual([null, null]);
  const devices = lfoTrack().devices.map((device) => Object.assign({}, device, { bypassed: true }));
  expect(chips({ devices })).toEqual(["デバイスがバイパス中なので、聞こえない", null]);
  const crush = { type: "device_param", device: 1003, param: "crush_bits" } as const;
  const off = lfo({ targets: [{ target: crush, depth: 0.1 }] });
  expect(chipsOf(song, lfoTrack(), off).map(({ idle }) => idle)).toEqual(["つまみがオフなので、動かない"]);
});
