// 取り込み・確認の仕事が終わるまでに起きること: 選んでいたトラックや文書が替わる、やめる、断られる、誰かがファイルを直す。
import { act, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import type { AssetDepth, AssetReport, AssetStatus, Project, View } from "../types";
import { answering, endJob, external, jobBecomes, lastRequest, NEXT_DOC, requests, seen, tellJob } from "./appHarness";
import { settled } from "./chainHarness";
import { track } from "./fixtures";
import { asset, samplerDevice } from "./samplerFixture";
import { face, loaded, openSampler, samplerApp, song } from "./samplerHarness";

vi.mock(import("../api"));

const list = () => within(face().getByRole("list", { name: "プロジェクトの音声ファイル" }));
const dialog = () => within(screen.getByRole("alertdialog", { name: "音声ファイル" }));
const bar = () => within(screen.getByRole("contentinfo"));
const pick = (user: { click: (element: Element) => Promise<void> }, name: string) =>
  user.click(face().getByRole("button", { name }));

beforeEach(() => {
  vi.mocked(api.pickAudioFile).mockReset().mockResolvedValue("/tmp/found.wav");
});

const JOB = "00000000000000b1.3";
const IMPORT = { op: "asset_import", path: "/tmp/found.wav", ...seen(0) } as const;

/** 取り込みを始めた画面。探す文字は `kick`。 */
async function importing(path = "/tmp/found.wav") {
  vi.mocked(api.pickAudioFile).mockResolvedValue(path);
  const user = await openSampler();
  answering({ started: JOB, job: { id: JOB, kind: "import", state: "running", done_bytes: 0 } });
  await pick(user, "音を選ぶ…");
  await user.keyboard("kick");
  await pick(user, "取り込む…");
  await settled();
  tellJob({ id: JOB, kind: "import", state: "running", done_bytes: 0 });
  expect(bar().getByRole("button", { name: "やめる" })).toBeDefined();
  answering(samplerApp);
  return user;
}
const ADDED: Project = { ...song(), assets: [...(song().assets ?? []), asset(42, "found.wav")] };
const [BASS] = ADDED.tracks;

test("a file that was just imported is not hidden by the words typed before", async () => {
  await importing();
  expect(list().getAllByRole("button")).toHaveLength(1);
  endJob(JOB, IMPORT, { revision: 1, project: ADDED });
  await settled();
  expect(list().getByRole("button", { name: /found\.wav/u })).toBeDefined();
  expect(face().getByRole("textbox")).toHaveProperty("value", "");
});

test("the path goes out exactly as it was picked, spaces and all", async () => {
  await importing("/tmp/ found .wav ");
  expect(lastRequest()).toMatchObject({ op: "asset_import", path: "/tmp/ found .wav " });
});

test.each<[string, Partial<View>]>([
  ["the track is gone", { project: { ...ADDED, tracks: [] } }],
  [
    "the instrument is another one",
    {
      project: {
        ...ADDED,
        tracks: [{ ...track(BASS), devices: [{ ...samplerDevice(40), instrument: "saw" as const }] }],
      },
    },
  ],
  ["another document is open", { document: NEXT_DOC, project: song(null) }],
])("an import that ends when %s chooses nothing and leaves no progress", async (_what, now) => {
  await importing();
  act(() => {
    external({ revision: 1, ...now }, { op: "show" });
  });
  endJob(JOB, IMPORT, { revision: 2 });
  tellJob(null);
  await settled();
  expect(requests()).toHaveLength(1);
  expect(screen.queryByRole("button", { name: "やめる" })).toBeNull();
});

test.each([
  ["cancelled", "cancelled by the user"],
  ["rejected", "not a WAV"],
] as const)("an import that is %s says why, chooses nothing and keeps what was typed", async (kind, message) => {
  await importing();
  endJob(JOB, IMPORT, { kind, message });
  tellJob(null);
  await settled();
  expect(requests()).toHaveLength(1);
  expect(screen.queryByRole("button", { name: "やめる" })).toBeNull();
  expect(face().getByRole("alert").textContent).toContain(message);
  expect(face().getByRole("textbox")).toHaveProperty("value", "kick");
  jobBecomes(null);
});

test("a sound waiting to be read stops saying so when another output makes it ready", async () => {
  await openSampler({ samples: [loaded(40, "waiting")] });
  expect(face().getByRole("status")).toBeDefined();
  act(() => {
    external({ samples: [loaded(40)] }, { op: "audio_restart" });
  });
  expect(face().queryByRole("status")).toBeNull();
});

const file = (id: number, state: AssetStatus, checked: AssetDepth = "length") => ({
  asset: id,
  file: `${id}.wav`,
  state,
  checked,
});
const REPORT: AssetReport = { unused: [], restored: [], removed: [], left: [], quarantine: [] };
const rows = () =>
  dialog()
    .getAllByRole("listitem")
    .map((row) => row.querySelector(".recovery-entry")?.lastElementChild?.textContent);

test("a checked file that somebody mends is not called broken any more, in the list or in the bar", async () => {
  const user = await openSampler({ asset_files: [file(40, "ok"), file(41, "ok")] });
  await pick(user, "音を選ぶ…");
  await pick(user, "一覧…");
  const verified = [file(40, "ok", "content"), file(41, "changed", "content")];
  answering({ asset_report: { ...REPORT, verified } });
  await user.click(dialog().getByRole("button", { name: "中身を確かめる" }));
  await settled();
  expect(rows()).toEqual(["中身が違う", "あり (中身も確認済み)"]);
  // 長さが同じなので、アプリに見える状態は変わらない。しるしは、一覧と同じ数を言う。
  await user.click(dialog().getByRole("button", { name: "閉じる (Esc)" }));
  await user.click(bar().getByRole("button", { name: "使えない音声ファイル 1 件" }));
  act(() => {
    external({}, { op: "asset_locate", asset: { id: 41 }, path: "/tmp/pad.wav" });
  });
  expect(rows()).toEqual(["あり (中身も確認済み)", "あり"]);
  expect(screen.queryByRole("button", { name: /使えない/u, hidden: true })).toBeNull();
});
