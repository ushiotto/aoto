// 音声ファイルの一覧と、取り込む・探す・差し替える・確かめる。どれも依頼 1 つで、仕事になる。
import { act, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import type { AssetReport, AssetStatus, Job } from "../types";
import {
  answering,
  endJob,
  external,
  jobBecomes,
  lastRequest,
  live,
  renderApp,
  requests,
  seen,
  serve,
  tellJob,
} from "./appHarness";
import { settled } from "./chainHarness";
import { view } from "./fixtures";
import { face, KICK, loaded, openSampler, PAD, song } from "./samplerHarness";
import { asset } from "./samplerFixture";

vi.mock(import("../api"));

const file = (id: number, state: AssetStatus) => ({ asset: id, file: `${id}.wav`, state, checked: "length" as const });
const HELP = "1 audio file(s) are not in /tmp/song.aoto.assets.";
const MISSING = view({
  project: song(),
  asset_files: [file(40, "missing"), file(41, "ok")],
  asset_folder: "/tmp/song.aoto.assets",
  asset_help: HELP,
  samples: [loaded(40, "missing")],
});
const REPORT: AssetReport = { unused: [], restored: [], removed: [], left: [], quarantine: [] };
const JOB = "00000000000000b1.3";
const running: Job = { id: JOB, kind: "import", state: "running", done_bytes: 0 };

const dialog = () => within(screen.getByRole("alertdialog", { name: "音声ファイル" }));
const rows = () =>
  dialog()
    .getAllByRole("listitem")
    .map((row) => row.querySelector(".recovery-entry")?.lastElementChild?.textContent);

async function openList(start = MISSING) {
  serve(start);
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "使えない音声ファイル 1 件" }));
  return user;
}

beforeEach(() => {
  vi.mocked(api.pickAudioFile).mockResolvedValue("/tmp/found.wav");
});

test("missing files are marked in the bar; the list says which, where they were looked for and what helps", async () => {
  const user = await openList();
  expect(rows()).toEqual(["見つからない", "あり"]);
  expect(dialog().getByText(/song\.aoto\.assets$/u)).toBeDefined();
  expect(dialog().getByText(HELP)).toBeDefined();
  // あるファイルに「探す」は無い。
  expect(dialog().queryByRole("button", { name: "pad.wav を探す" })).toBeNull();
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(requests()).toEqual([]);
});

test("locating sends the file that was picked; when it is found the mark goes away", async () => {
  const user = await openList();
  answering({ revision: 1, asset_files: [file(40, "ok"), file(41, "ok")] });
  await user.click(dialog().getByRole("button", { name: "kick.wav を探す" }));
  await settled();
  expect(requests()).toEqual([{ op: "asset_locate", asset: { id: 40 }, path: "/tmp/found.wav", ...seen(0) }]);
  expect(rows()).toEqual(["あり", "あり"]);
  await user.click(dialog().getByRole("button", { name: "閉じる (Esc)" }));
  expect(screen.queryByRole("button", { name: /使えない/u })).toBeNull();
});

test("replacing says so in the request, and a refusal is shown where the user is", async () => {
  const user = await openList();
  answering({ kind: "rejected", message: "not a WAV" });
  await user.click(dialog().getByRole("button", { name: "pad.wav を差し替える" }));
  await settled();
  expect(lastRequest()).toMatchObject({ op: "asset_locate", asset: { id: 41 }, replace: true });
  expect(dialog().getByRole("alert").textContent).toBe("not a WAV");
  // 次に開いたときには、残っていない。
  await user.keyboard("{Escape}");
  await user.click(screen.getByRole("button", { name: "使えない音声ファイル 1 件" }));
  expect(dialog().queryByRole("alert")).toBeNull();
});

test("nothing is sent when the choice is given up, or when the file was replaced while choosing", async () => {
  const user = await openList();
  vi.mocked(api.pickAudioFile).mockResolvedValueOnce(null);
  await user.click(dialog().getByRole("button", { name: "kick.wav を探す" }));
  await settled();
  expect(dialog().queryByRole("alert")).toBeNull();
  // 画面に知らせが届く前に、CLI が中身を替えた。
  external({ revision: 1, project: { ...song(), assets: [asset(40, "kick.wav", "zz"), PAD] } }, { op: "show" }, false);
  await user.click(dialog().getByRole("button", { name: "kick.wav を探す" }));
  await settled();
  expect(requests()).toEqual([]);
  expect(dialog().getByRole("alert").textContent).toContain("別の中身");
});

test("a verified list shows what only reading the content can tell, until that file is located", async () => {
  const user = await openList();
  const checked = [file(40, "missing"), { ...file(41, "changed"), checked: "content" as const }];
  answering({ asset_report: { ...REPORT, verified: checked } });
  await user.click(dialog().getByRole("button", { name: "中身を確かめる" }));
  await settled();
  expect(lastRequest()).toEqual({ op: "asset_verify" });
  expect(rows()).toEqual(["見つからない", "中身が違う"]);
  // 通し番号は進まないが、行は出る。
  expect(screen.getByText("$ aoto --live asset-verify")).toBeDefined();
  answering({ revision: 1 });
  await user.click(dialog().getByRole("button", { name: "pad.wav を探す" }));
  await settled();
  expect(rows()).toEqual(["見つからない", "あり"]);
});

test("importing is a job with its progress and a way to stop, and does not choose the file for the track", async () => {
  const user = await openSampler();
  answering({ started: JOB, job: running });
  await user.click(face().getByRole("button", { name: "音を選ぶ…" }));
  await user.click(face().getByRole("button", { name: "取り込む…" }));
  await settled();
  const request = { op: "asset_import", path: "/tmp/found.wav", ...seen(0) } as const;
  expect(lastRequest()).toEqual(request);
  tellJob(running);
  expect(within(screen.getByRole("contentinfo")).getByRole("button", { name: "やめる" })).toBeDefined();
  const added = { ...song(), assets: [KICK, PAD, asset(42, "found.wav")] };
  endJob(JOB, request, { revision: 1, project: added });
  await settled();
  expect(requests()).toHaveLength(1);
  const [first] = within(face().getByRole("list", { name: "プロジェクトの音声ファイル" })).getAllByRole("button");
  expect(first?.textContent).toContain("found.wav");
  expect(screen.getByText(live("asset-import /tmp/found.wav"))).toBeDefined();
});

test("a job that runs while the list is open shows its progress there and can be stopped", async () => {
  const user = await openList();
  tellJob({ ...running, kind: "verify" });
  await user.click(dialog().getByRole("button", { name: "やめる" }));
  await settled();
  expect(lastRequest()).toEqual({ op: "job_cancel", job: JOB });
  act(() => {
    jobBecomes(null);
  });
});
