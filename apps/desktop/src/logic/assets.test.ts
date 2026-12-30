import { expect, test } from "vitest";
import { project, track, view } from "../test/fixtures";
import { asset, samplerDevice } from "../test/samplerFixture";
import type { AssetStatus } from "../types";
import type { Checked } from "./assetCheck";
import {
  assetMark,
  assetRequest,
  assetRows,
  collecting,
  fileTitle,
  importing,
  locating,
  needsFile,
  PURGE,
  removeAsset,
  restoring,
  UNUSED,
  VERIFY,
} from "./assets";
import { audioClip, loops } from "../test/clipFixtures";

const FILES = [asset(40, "kick.wav", "aa"), asset(41, "snare.wav", "bb")] as const;
const file = (id: number, state: AssetStatus) => ({ asset: id, file: `${id}.wav`, state, checked: "length" as const });
const SEEN = view({
  revision: 4,
  project: project({ tracks: [track({ devices: [samplerDevice(41)] })], assets: [...FILES] }),
  asset_files: [file(40, "ok"), file(41, "ok")],
});
const WHERE = { expected_document: SEEN.document, expected_revision: 4 };

const [KICK, SNARE] = FILES;
const NOW = { document: SEEN.document, path: SEEN.path, revision: 4 };
const CHECKED: Checked = {
  of: NOW,
  states: new Map([
    [40, "ok"],
    [41, "changed"],
  ]),
};

test("what was pressed becomes a request on the state read just before, with the path exactly as picked", () => {
  const path = "/tmp/ a.wav ";
  expect(assetRequest(importing(), SEEN, path)).toEqual({ op: "asset_import", path, ...WHERE });
  expect(assetRequest(locating(KICK, false), SEEN, path)).toEqual({
    op: "asset_locate",
    asset: { id: 40 },
    path,
    ...WHERE,
  });
  expect(assetRequest(locating(SNARE, true), SEEN, path)).toMatchObject({ asset: { id: 41 }, replace: true });
  expect(assetRequest(VERIFY, SEEN, "")).toEqual({ op: "asset_verify" });
  expect([importing(), locating(KICK, false), VERIFY].map((aim) => needsFile(aim))).toEqual([true, true, false]);
});

test("the rows say who uses each file, and the broken ones come first", () => {
  const rows = assetRows({ ...SEEN, asset_files: [file(40, "ok"), file(41, "missing")] }, null);
  expect(rows.map((row) => [row.asset.id, row.state, row.broken])).toEqual([
    [41, "見つからない", true],
    [40, "あり", false],
  ]);
  expect(rows[0]?.detail).toContain("Bass");
  expect(rows[1]?.detail).toContain("どのサンプラーも、パッドも、クリップも使っていない");
});

test("a clip uses its file, too; an import can say into which slot", () => {
  const clipped = { ...SEEN.project, tracks: [loops([audioClip({ id: 51, asset: 40 })])] };
  expect(assetRows({ ...SEEN, project: clipped }, null).find((row) => row.asset.id === 40)?.detail).toContain("Loops");
  const slot = { track: { id: 90 }, scene: { id: 1 } };
  const into = { type: "slot", ...slot };
  expect(assetRequest(importing(slot), SEEN, "/a.wav")).toEqual({ op: "asset_import", into, path: "/a.wav", ...WHERE });
});

test("a checked content is said only of what was checked, and never over what is seen now", () => {
  const states = (now = SEEN) => assetRows(now, CHECKED).map(({ state }) => state);
  expect(states()).toEqual(["中身が違う", "あり (中身も確認済み)"]);
  expect(states({ ...SEEN, asset_files: [file(40, "missing"), file(41, "ok")] })).toEqual([
    "見つからない",
    "中身が違う",
  ]);
  for (const change of [{ document: "00000000000000a1.7" }, { path: "/tmp/other.aoto" }, { revision: 5 }])
    expect(states({ ...SEEN, ...change })).toEqual(["あり", "あり"]);
});

test("the mark counts the same files as the list calls broken, the checked ones too", () => {
  expect(assetMark(null, null)).toBeNull();
  expect(assetMark(view(), null)).toBeNull();
  expect(assetMark(SEEN, null)).toBeNull();
  expect(assetMark(SEEN, CHECKED)).toContain("1 件");
  expect(assetMark({ ...SEEN, revision: 5 }, CHECKED)).toBeNull();
  const broken = { ...SEEN, asset_files: [file(40, "missing"), file(41, "unreadable")] };
  expect(assetMark(broken, CHECKED)).toContain("2 件");
});

test("the housekeeping asks for no file; what changes files says what it was based on", () => {
  const aims = [UNUSED, PURGE, restoring("quarantine-a"), collecting("/tmp/old.assets")];
  expect(aims.some((aim) => needsFile(aim))).toBe(false);
  expect(aims.map((aim) => assetRequest(aim, SEEN, ""))).toEqual([
    { op: "asset_unused" },
    { op: "asset_purge", ...WHERE },
    { op: "asset_restore", folder: "quarantine-a", ...WHERE },
    { op: "asset_collect", folder: "/tmp/old.assets", ...WHERE },
  ]);
  expect(removeAsset(KICK)).toEqual({ type: "asset_remove", asset: { id: 40 } });
});

test("a file of the project is called by the name of its sound", () => {
  expect(fileTitle(SEEN, "41.wav")).toBe("snare.wav");
  expect(fileTitle(SEEN, "other.wav")).toBe("other.wav");
});

test("a sound is only offered for removal when it is known that nothing uses it", () => {
  const why = (seen: typeof SEEN) => assetRows(seen, null).map(({ whyKept }) => whyKept);
  expect(why(SEEN).filter((text) => text === null)).toHaveLength(1);
  expect(why(SEEN).join("")).toContain("が使っています");
});
