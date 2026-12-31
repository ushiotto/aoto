// 音声ファイルの片づけ: 一覧から外す、使われていないファイルを隔離する・戻す、写せなかったファイルを集める。
import { screen, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { AssetReport, QuarantinedAssets, View } from "../types";
import { answering, endJob, lastRequest, renderApp, requests, seen, sent, serve } from "./appHarness";
import { settled } from "./chainHarness";
import { project, view } from "./fixtures";
import { drumTrack, padOn } from "./padFixture";
import { asset } from "./samplerFixture";

vi.mock(import("../api"));

const FOLDER = "/tmp/song.aoto.assets";
const file = (id: number, state: "ok" | "missing") => ({
  asset: id,
  file: `${id}.wav`,
  state,
  checked: "length" as const,
});
const SONG: Partial<View> = {
  project: project({
    tracks: [drumTrack([padOn(1, 36, 40, { name: "Kick" })])],
    assets: [asset(40, "kick.wav"), asset(41, "spare.wav")],
  }),
  asset_folder: FOLDER,
  asset_files: [file(40, "missing"), file(41, "ok")],
};
const REPORT: AssetReport = { unused: [], restored: [], removed: [], left: [], quarantine: [] };
const batch = (at: string, name: string): QuarantinedAssets => ({
  folder: `quarantine-${name}`,
  at,
  why: "unused",
  files: [{ file: `${name}.wav`, bytes: 2048 }],
});
const LONG_AGO = batch("2020-01-01T00:00:00Z", "old");
const LATELY = batch("2999-01-01T00:00:00Z", "40");
const UNUSED = { ...REPORT, unused: [{ file: "a.wav", bytes: 1024 }] };

const dialog = () => within(screen.getByRole("alertdialog", { name: "音声ファイル" }));
const press = (name: RegExp | string) => dialog().getByRole("button", { name });

const ask = () => screen.queryByRole("alertdialog", { name: "隔離してよいか" });
const bar = () => screen.queryByRole("region", { name: "写せなかった音声ファイル" });

async function openList() {
  serve(view(SONG));
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "使えない音声ファイル 1 件" }));
  return user;
}
async function look(report: AssetReport) {
  const user = await openList();
  answering({ asset_report: report });
  await user.click(press("使われていないファイルを調べる"));
  await settled();
  return user;
}

test("a sound nobody uses leaves the list; one that a pad uses stays, and says who uses it", async () => {
  const user = await openList();
  const kept = press("kick.wav を外す");
  expect(kept.getAttribute("aria-description")).toMatch(/^Drums が使っています/u);
  await user.click(kept);
  expect(requests()).toEqual([]);
  await user.click(press("spare.wav を外す"));
  expect(sent()).toEqual({ type: "asset_remove", asset: { id: 41 } });
});

test("unused files are looked for, counted and put away", async () => {
  const user = await look(UNUSED);
  expect(lastRequest()).toEqual({ op: "asset_unused" });
  expect(dialog().getByText("使われていない 1 ファイル、1.0 KiB")).toBeDefined();
  answering({ asset_report: { ...UNUSED, moved_to: "quarantine-new" } });
  await user.click(press("隔離する"));
  await settled();
  expect(lastRequest()).toEqual({ op: "asset_purge", ...seen(0) });
  expect(dialog().getByText("1 ファイル、1.0 KiB を隔離した")).toBeDefined();
});

const REFUSED = { kind: "rejected", message: "nothing was purged: 1 of the audio files is missing" } as const;
const JOB = "00000000000000b1.4";
const alert = () => dialog().getByRole("alert");

test("putting away that its job refuses says the same, at the same place, as one refused at once", async () => {
  const user = await look(UNUSED);
  answering(REFUSED);
  await user.click(press("隔離する"));
  await settled();
  const [said, place] = [alert().textContent, alert().parentElement?.className];
  expect(said).toContain(REFUSED.message);
  answering({ started: JOB, job: { id: JOB, kind: "purge", state: "running", done_bytes: 0 } });
  await user.click(press("隔離する"));
  await settled();
  expect(dialog().queryByRole("alert")).toBeNull();
  endJob(JOB, { op: "asset_purge", ...seen(0) }, REFUSED);
  await settled();
  expect([alert().textContent, alert().parentElement?.className]).toEqual([said, place]);
});

test("what would be deleted for good is asked about first, and Escape only takes the question away", async () => {
  const user = await look({ ...UNUSED, quarantine: [LONG_AGO] });
  const before = requests().length;
  await user.click(press("隔離する"));
  expect(ask()?.textContent).toContain("1 ファイル、2.0 KiB は、いっしょに消える。これは戻せない");
  await user.keyboard("{Escape}");
  expect(ask()).toBeNull();
  expect(dialog().getByText("音声ファイル").parentElement?.contains(document.activeElement)).toBe(true);
  expect(requests()).toHaveLength(before);
  await user.click(press("隔離する"));
  await user.click(press("隔離して、消す"));
  expect(lastRequest()).toMatchObject({ op: "asset_purge" });
});

test("the question is about the files it named: looking again ends it", async () => {
  const user = await look({ ...UNUSED, quarantine: [LONG_AGO] });
  await user.click(press("隔離する"));
  answering({ asset_report: { ...UNUSED, quarantine: [LONG_AGO, batch("2020-01-02T00:00:00Z", "older")] } });
  await user.click(press("使われていないファイルを調べる"));
  await settled();
  expect(ask()).toBeNull();
  await user.click(press("隔離する"));
  expect(ask()?.textContent).toContain("2 ファイル、4.0 KiB");
});

test("what falls due while the list is open is asked about too, at the press that would delete it", async () => {
  const clock = vi.spyOn(Date, "now");
  const at = (day: string) => clock.mockReturnValue(Date.parse(`${day}T00:00:00Z`));
  at("2026-12-30");
  const quarantine = [batch("2026-12-01T00:00:00Z", "first"), batch("2026-12-02T00:00:00Z", "second")];
  const user = await look({ ...UNUSED, quarantine });
  const before = requests().length;
  at("2026-12-31");
  await user.click(press("隔離する"));
  expect(ask()?.textContent).toContain("1 ファイル、2.0 KiB");
  at("2027-01-01");
  await user.click(press("隔離して、消す"));
  expect(ask()?.textContent).toContain("2 ファイル、4.0 KiB");
  expect(requests()).toHaveLength(before);
  await user.click(press("隔離して、消す"));
  expect(lastRequest()).toMatchObject({ op: "asset_purge" });
  clock.mockRestore();
});

test("nothing to put away, nothing to press", async () => {
  await look(REPORT);
  expect(dialog().getByText("使われていないファイルは、ありません")).toBeDefined();
  expect(press("隔離する")).toHaveProperty("disabled", true);
});

test("a folder in quarantine is put back, also from the row of the file that is missing", async () => {
  const user = await look({ ...REPORT, quarantine: [LATELY] });
  const back = { op: "asset_restore", folder: "quarantine-40", ...seen(0) };
  await user.click(press("kick.wav を隔離から戻す"));
  await settled();
  expect(lastRequest()).toEqual(back);
  await user.click(press("使われていないファイルを調べる"));
  await settled();
  await user.click(press(/unused、1 ファイル、2\.0 KiB を戻す$/u));
  expect(lastRequest()).toEqual(back);
});

test("files a save could not take along are told until they are put away or collected", async () => {
  const from = "/tmp/old.assets";
  serve(view({ ...SONG, path: "/tmp/song.aoto" }));
  const user = await renderApp();
  answering({ left_behind: { from, files: [{ file: "40.wav", reason: "it is gone" }] } });
  await user.click(screen.getByRole("button", { name: "Save" }));
  await settled();
  expect(bar()?.textContent).toContain("音声ファイル 1 個を、新しい保存先へ写せなかった");
  expect(bar()?.textContent).toContain("kick.wav: it is gone");
  await user.click(screen.getByRole("button", { name: "集める" }));
  await settled();
  expect(lastRequest()).toMatchObject({ op: "asset_collect", folder: from });
  await user.click(screen.getByRole("button", { name: "写せなかった音声ファイルの知らせを片づける" }));
  expect(bar()).toBeNull();
});
