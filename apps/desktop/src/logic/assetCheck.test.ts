// 中身まで確かめた結果は、その文書・保存先・revision のものとしてだけ出し、ファイルが直ったら忘れる。
import { expect, test } from "vitest";
import { project, view } from "../test/fixtures";
import { asset } from "../test/samplerFixture";
import type { AssetReport, AssetStatus, Request, SampleStatus, View } from "../types";
import { checkedAfter, checkedFor, resultIn, stillChecked } from "./assetCheck";

const EMPTY: AssetReport = { unused: [], restored: [], removed: [], left: [], quarantine: [] };
const file = (id: number, state: AssetStatus) => ({ asset: id, file: `${id}.wav`, state, checked: "length" as const });
const sound = (id: number, state: SampleStatus) => ({
  asset: id,
  state,
  bytes: 1,
  form: "sound" as const,
  broken_samples: 0,
});
const A = view({
  revision: 4,
  path: "/tmp/a.aoto",
  project: project({ assets: [asset(40, "kick.wav", "aa"), asset(41, "pad.wav", "bb")] }),
  asset_files: [file(40, "ok"), file(41, "ok")],
  samples: [sound(41, "damaged")],
});
const OTHER = "00000000000000a1.7";
const REPORT: AssetReport = { ...EMPTY, verified: [file(40, "ok"), file(41, "changed")] };
const RESULT = resultIn({ ...A, asset_report: REPORT });
const states = (checked: ReturnType<typeof stillChecked>) =>
  checked === null ? null : Object.fromEntries(checked.states);
const changed = (change: Partial<View>) => states(stillChecked(RESULT, A, { ...A, ...change }));
const after = (request: Request) => states(checkedAfter(RESULT, request));
const ALL = { 40: "ok", 41: "changed" };

test("a result belongs to the document, place and revision it was made for", () => {
  expect(resultIn(A)).toBeNull();
  expect(states(checkedFor(RESULT, A))).toEqual(ALL);
  const elsewhere: Partial<View>[] = [{ document: OTHER }, { path: "/tmp/b.aoto" }, { path: null }, { revision: 5 }];
  for (const change of elsewhere) expect(checkedFor(RESULT, { ...A, ...change })).toBeNull();
});

test("a result asked for after another document was opened is not taken for that document", () => {
  const of = { document: A.document, path: A.path, revision: A.revision };
  const late = resultIn({ ...A, document: OTHER, asset_report: REPORT, result_of: of });
  expect(late?.of).toEqual(of);
  expect(checkedFor(late, { ...A, document: OTHER })).toBeNull();
  expect(states(checkedFor(late, A))).toEqual(ALL);
});

test("what is seen to change on the disk, or is read after all, is no longer what was checked", () => {
  expect(changed({})).toEqual(ALL);
  expect(changed({ asset_files: [file(40, "missing"), file(41, "ok")] })).toEqual({ 41: "changed" });
  expect(changed({ samples: [sound(41, "loading")] })).toEqual(ALL);
  expect(changed({ samples: [sound(41, "ready")] })).toEqual({ 40: "ok" });
  // 確かめて良かったものは、読み込めても、そのまま。
  expect(changed({ samples: [sound(40, "ready"), sound(41, "damaged")] })).toEqual(ALL);
  expect(changed({ path: "/tmp/b.aoto" })).toBeNull();
  expect(states(stillChecked(RESULT, null, A))).toEqual(ALL);
});

test("a request that may have mended a file without changing how it looks forgets what was said of it", () => {
  const path = "/tmp/a.wav";
  expect(after({ op: "asset_locate", asset: { id: 41 }, path })).toEqual({ 40: "ok" });
  const all: Request[] = [
    { op: "asset_locate", asset: 2, path },
    { op: "asset_import", path },
    { op: "asset_collect", folder: "/tmp" },
    { op: "asset_restore" },
    { op: "asset_purge" },
  ];
  for (const request of all) expect(after(request)).toBeNull();
  expect(after({ op: "asset_verify" })).toEqual(ALL);
  expect(checkedAfter(null, { op: "asset_import", path })).toBeNull();
});
