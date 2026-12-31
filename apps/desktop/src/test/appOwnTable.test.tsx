// 音声ファイルから作った表の欄: 選ぶ・外す、読み込みの状態、波形 1 周期の絵。
import { screen, waitFor, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import * as api from "../api";
import type { Source } from "../logic/sampler";
import type { AssetId, SampleStatus, View } from "../types";
import { external, lastRequest, live, renderApp, seen, sent, serve } from "./appHarness";
import { settled } from "./chainHarness";
import { project, track, view } from "./fixtures";
import { asset, samplerDevice } from "./samplerFixture";
import { loaded } from "./samplerHarness";

vi.mock(import("../api"));

const WAVES = asset(40, "teeth.wav", "aa", { frames: 2 * 2048, channels: 1 });
const SHORT = asset(41, "one.wav", "bb", { frames: 600 });
const SOURCE = "Bass 1 Source";

const song = (table: AssetId | null, own: Partial<Source> = {}) =>
  project({
    tracks: [track({ devices: [samplerDevice(null, { instrument: "wavetable", wt_table: "own", table, ...own })] })],
    assets: [WAVES, SHORT],
  });
const made = (id: AssetId, state: SampleStatus = "ready") => ({ ...loaded(id, state), form: "table" as const });

async function openTable(change: Partial<View>) {
  serve(view({ project: song(40), samples: [made(40)], ...change }));
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass のデバイスチェーン" }));
  return user;
}
const face = () => within(screen.getByRole("region", { name: `${SOURCE} の表` }));
const shape = () =>
  face()
    .getByRole("figure", { name: `${SOURCE} の波形` })
    .querySelector(".wave-shape")
    ?.getAttribute("d");

test("a file is chosen as the table and taken off, each with one command", async () => {
  const user = await openTable({ project: song(null), samples: [] });
  expect(face().getByText(/表を選ぶまで、このトラックは鳴りません/u)).toBeDefined();
  await user.click(face().getByRole("button", { name: "表を選ぶ…" }));
  await user.click(face().getByRole("button", { name: /teeth\.wav/u }));
  expect(lastRequest()).toEqual({
    op: "dispatch",
    command: { type: "track_set_table", track: { id: 10 }, asset: { id: 40 } },
    ...seen(0),
  });
  expect(await screen.findByText(live("track-set-table id:10 id:40"))).toBeDefined();
  external({ revision: 2, project: song(40), samples: [made(40)] }, { op: "show" });
  await settled();
  await user.click(face().getByRole("button", { name: "外す" }));
  expect(sent()).toEqual({ type: "track_clear_table", track: { id: 10 } });
});

test("the wave comes from the app once the table is loaded, and is asked for once", async () => {
  await openTable({ samples: [made(40, "loading")] });
  expect(face().getByText("波形 2 個")).toBeDefined();
  expect(face().getByText(/読み込んでいます/u)).toBeDefined();
  expect(shape()).toBe("");
  expect(vi.mocked(api.read)).not.toHaveBeenCalled();
  external({ project: song(40), samples: [made(40)] }, { op: "show" });
  // はじめの位置は、はじめの波形 (下の端)。
  await waitFor(() => {
    expect(shape()).toMatch(/^M0 100L/u);
  });
  // つまみを動かしても、尋ね直さない。
  external({ project: song(40, { wt_position: 1 }), samples: [made(40)] }, { op: "show" });
  await waitFor(() => {
    expect(shape()).toMatch(/^M0 0L/u);
  });
  expect(vi.mocked(api.read).mock.calls).toEqual([[{ op: "table_outline", asset: { id: 40 } }]]);
});

test("a table that was left out says so, although the same file plays as a sound", async () => {
  const user = await openTable({ project: song(41), samples: [loaded(41), made(41, "over_budget")] });
  expect(face().getByText("one.wav")).toBeDefined();
  expect(face().getByText(/波形 1 個 \(600 フレーム/u)).toBeDefined();
  expect(face().getByText(/上限を超えるので、鳴りません \(この表は/u)).toBeDefined();
  await user.click(face().getByRole("button", { name: "別の表を選ぶ…" }));
  expect(face().getByRole("list", { name: "プロジェクトの音声ファイル" })).toBeDefined();
});
