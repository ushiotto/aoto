import { expect, test } from "vitest";
import type { Project, View } from "../types";
import { placement } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import { view, transport } from "../test/fixtures";
import { askTime, deleteTime, insertTime, liveTime, shownTime } from "./songTime";

const TARGET = { type: "track_mix", param: "volume_db" } as const;
const lined = (project: Project, at = 1): Project => ({
  ...project,
  master: { ...project.master, lines: [{ at, target: TARGET, points: 2 }] },
});
const song = (start: number, end: number, ...placed: [number, number][]): Project => ({
  ...songProject(placed.map(([from, to], at) => placement(at + 1, from, to))),
  transport: transport({ loop: { enabled: false, start, end } }),
});
const askedOf = (project: Project) => askTime(view({ project }), null);
/** 見せる言葉。何も失わないなら、無い。 */
const words = (project: Project) =>
  [askedOf(project)].flatMap((held) => (held ? [shownTime(project, held).words] : []));
/** `own` で見せたものが、`next` でも残るか。 */
const stays = (own: View, next: View) => [askTime(own, null)].map((held) => held && liveTime(held, next) !== null);
const told = (action: ReturnType<typeof insertTime>, project: Project) =>
  "explained" in action ? [action.explained(project), action.refusal(project)] : action.type;

test("the loop's range says where and how long, whether the loop is on or not", () => {
  const project = song(8, 16, [0, 12]);
  expect(insertTime(project)).toEqual({ type: "arrange_insert_time", at: 8, length: 8 });
  expect(deleteTime(project)).toEqual({ type: "arrange_delete_time", start: 8, end: 16 });
});

test("nothing from the range on: the reason is told and nothing is sent", () => {
  const project = song(8, 16, [0, 8]);
  const why = [null, "ループの範囲とその後ろには、曲に動かすものがありません"];
  expect([told(insertTime(project), project), told(deleteTime(project), project)]).toEqual([why, why]);
  expect(told(insertTime(lined(project)), project)).toBe("arrange_insert_time");
});

test("what a deleted range takes is counted before it goes, and an empty range asks nothing", () => {
  expect(words(song(8, 16, [0, 4], [20, 24]))).toEqual([]);
  expect(words(song(8, 16, [0, 10], [10, 12], [12, 20]))).toEqual([
    "範囲を抜く・2 つを切る・1 つを消す・もう 1 度押すと決まる",
  ]);
  expect(words(lined(song(8, 16, [20, 24])))).toEqual(["範囲を抜く・ここにある線の点も消す・もう 1 度押すと決まる"]);
});

test("what was shown is dropped when the range, the song, a line or the document changes", () => {
  const project = lined(song(8, 16, [0, 10]));
  const own = view({ project });
  const after = (next: Partial<typeof own>) => stays(own, { ...own, ...next });
  expect(after({ project: { ...project } })).toEqual([true]);
  for (const next of [
    { project: lined(song(8, 17, [0, 10])) },
    { project: lined(song(8, 16, [0, 11])) },
    { project: lined(song(8, 16, [0, 10]), 2) },
    { document: "other" },
  ])
    expect(after(next)).toEqual([false]);
});
