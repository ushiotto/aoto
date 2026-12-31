import { expect, test } from "vitest";
import type { Project, SignatureChange, View } from "../types";
import { change } from "../test/songSignature";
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

test("the changes of the signature move with the time, and the ones that go are counted before", () => {
  const signatures = [change(8, 3), change(11, 5), change(24, 7, 8)];
  const changed = (start: number, end: number): Project => ({ ...song(start, end), signatures });
  // 配置も線も無くても、うしろに変化があれば動く。
  expect([
    told(insertTime(changed(20, 24)), changed(20, 24)),
    told(deleteTime(changed(20, 24)), changed(20, 24)),
  ]).toEqual(["arrange_insert_time", "arrange_delete_time"]);
  expect(told(insertTime(changed(28, 32)), changed(28, 32))).toHaveLength(2);
  // 8 拍めと 11 拍めのうち、あとのほうは、うしろのものの拍子として残る。
  expect(words(changed(8, 16))).toEqual(["範囲を抜く・拍子の変化 1 個を消す・もう 1 度押すと決まる"]);
  expect(words(changed(0, 4))).toEqual([]);
});

const changed = (...signatures: SignatureChange[]) => ({ ...song(8, 16, [0, 10]), signatures });

test("what was shown is dropped when a change of the signature becomes another", () => {
  const own = view({ project: changed(change(12, 3)) });
  const after = (project: Project) => stays(own, { ...own, project });
  expect(after(changed(change(12, 3)))).toEqual([true]);
  expect([after(changed()), after(changed(change(12, 5)))]).toEqual([[false], [false]]);
});
