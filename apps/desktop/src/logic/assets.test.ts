import { expect, test } from "vitest";
import { project, track, view } from "../test/fixtures";
import { asset, samplerDevice } from "../test/samplerFixture";
import type { AssetReport, AssetStatus } from "../types";
import { assetMark, assetRows, forgotten, importRequest, locateRequest, NOT_VERIFIED, verifiedIn } from "./assets";

const FILES = [asset(40, "kick.wav", "aa"), asset(41, "snare.wav", "bb")];
const file = (id: number, state: AssetStatus) => ({ asset: id, file: `${id}.wav`, state, checked: "length" as const });
const EMPTY: AssetReport = { unused: [], restored: [], removed: [], left: [], quarantine: [] };
const SEEN = view({
  revision: 4,
  project: project({ tracks: [track({ devices: [samplerDevice(41)] })], assets: FILES }),
  asset_files: [file(40, "ok"), file(41, "ok")],
});
const WHERE = { expected_document: SEEN.document, expected_revision: 4 };
const [KICK, SNARE] = [asset(40, "kick.wav", "aa"), asset(41, "snare.wav", "bb")];

const REPORT = { ...EMPTY, verified: [file(40, "ok"), file(41, "changed")] };
const VERIFIED = verifiedIn({ ...SEEN, asset_report: REPORT }) ?? NOT_VERIFIED;

test("importing and locating carry the document and the revision that were seen", () => {
  expect(importRequest(SEEN, "/a.wav")).toEqual({ op: "asset_import", path: "/a.wav", ...WHERE });
  expect(locateRequest(KICK, SEEN, "/a.wav", false)).toEqual({
    op: "asset_locate",
    asset: { id: 40 },
    path: "/a.wav",
    ...WHERE,
  });
  expect(locateRequest(KICK, SEEN, "/a.wav", true)).toMatchObject({ replace: true });
});

test("a file that is not the one that was seen any more is not located", () => {
  expect(locateRequest(asset(40, "kick.wav", "cc"), SEEN, "/a.wav", false)).toBeNull();
  expect(locateRequest(asset(49, "kick.wav", "aa"), SEEN, "/a.wav", false)).toBeNull();
});

test("the rows say who uses each file, and the broken ones come first", () => {
  const rows = assetRows({ ...SEEN, asset_files: [file(40, "ok"), file(41, "missing")] }, NOT_VERIFIED);
  expect(rows.map((row) => [row.asset.id, row.state, row.broken])).toEqual([
    [41, "見つからない", true],
    [40, "あり", false],
  ]);
  expect(rows[0]?.detail).toContain("Bass");
  expect(rows[1]?.detail).toContain("どのサンプラーも使っていない");
});

test("a verified content is believed until the file is located or replaced, and never over what is seen now", () => {
  const states = (now = SEEN, known = VERIFIED) => assetRows(now, known).map(({ state }) => state);
  expect(states()).toEqual(["中身が違う", "あり (中身も確認済み)"]);
  expect(states({ ...SEEN, asset_files: [file(40, "missing"), file(41, "ok")] })).toEqual([
    "見つからない",
    "中身が違う",
  ]);
  expect(states(SEEN, forgotten(VERIFIED, SEEN.document, SNARE))).toEqual(["あり (中身も確認済み)", "あり"]);
  const replaced = { ...SEEN, project: { ...SEEN.project, assets: [KICK, asset(41, "snare.wav", "dd")] } };
  expect(states(replaced)).toEqual(["あり (中身も確認済み)", "あり"]);
  expect(states({ ...SEEN, document: "00000000000000a1.7" })).toEqual(["あり", "あり"]);
  expect(verifiedIn(SEEN)).toBeNull();
});

test("the mark counts the files that cannot be used", () => {
  expect(assetMark(null)).toBeNull();
  expect(assetMark(view())).toBeNull();
  expect(assetMark(SEEN)).toBeNull();
  expect(assetMark({ ...SEEN, asset_files: [file(40, "missing"), file(41, "unreadable")] })).toContain("2 件");
});
