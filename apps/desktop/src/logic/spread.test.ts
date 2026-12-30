// 落とす前に見せる行き先が、アプリの決めるところと同じこと: 同じ表を、アプリのテスト (crates/aoto-app/tests/assets/several.rs) も読む。
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";
import { clip, project, scenesOf, track } from "../test/fixtures";
import { drumTrack, padOn } from "../test/padFixture";
import { freeNotes, freeScenes, spotsAt } from "./spread";

interface Case {
  from: number;
  files: number;
  lands: number[] | null;
  free: number;
}
interface Table {
  slots: (Case & { scenes: number; filled: number[] })[];
  pads: (Case & { taken: number[] })[];
}

const TABLE = join(import.meta.dirname, "../../../../crates/aoto-app/tests/fixtures/spread.json");
const readTable = (): Table => JSON.parse(readFileSync(TABLE, "utf8"));
const { slots, pads } = readTable();
/** 断ったなら null。 */
const landed = (spots: ReturnType<typeof spotsAt>, part: "scenes" | "notes") =>
  typeof spots === "string" ? null : [...spots[part]];

it.each(slots)("$files files from scene $from of $scenes, with $filled filled", (one) => {
  const scenes = scenesOf(one.scenes);
  const clips = scenes.map(({ id }) => (one.filled.includes(id) ? clip({ id: 100 + id }) : null));
  const own = track({ id: 9, role: "audio", clips });
  const song = project({ scenes, tracks: [own] });
  const spots = spotsAt(song, one.files, { over: { track: 9, scene: one.from }, pad: null });
  expect([landed(spots, "scenes"), freeScenes(song, own, one.from).length]).toEqual([one.lands, one.free]);
});

it.each(pads)("$files files from note $from, with $taken taken", (one) => {
  const own = drumTrack(one.taken.map((note) => padOn(100 + note, note, null)));
  const under = { over: null, pad: { track: own.id, note: one.from, pad: null } };
  const spots = spotsAt(project({ tracks: [own] }), one.files, under);
  expect([landed(spots, "notes"), freeNotes(own, one.from).length]).toEqual([one.lands, one.free]);
});

it("a track that is no longer there, or no longer drums, takes nothing", () => {
  const under = { over: null, pad: { track: 9, note: 36, pad: null } };
  expect(spotsAt(project({ tracks: [track({ id: 9 })] }), 2, under)).toContain("もうドラムではありません");
  expect(freeScenes(project(), track({ id: 9, role: "audio" }), 99)).toEqual([]);
});
