// サンプラーの欄のテストの土台: 音を選ぶ・外す・値を変える依頼を、本物と同じ前提の確かめ方で中身に当てるアプリ役。
import { screen, waitFor, within } from "@testing-library/react";
import { expect, vi } from "vitest";
import * as api from "../api";
import type { Source } from "../logic/sampler";
import type { AssetId, Command, Project, Request, SampleState, SampleStatus, View } from "../types";
import { answering, renderApp, serve } from "./appHarness";
import { chainApp } from "./chainHarness";
import { project, track, view } from "./fixtures";
import { asset, samplerDevice } from "./samplerFixture";

export const KICK = asset(40, "kick.wav", "aa");
export const PAD = asset(41, "pad.wav", "bb");
export const SAMPLER = "Bass 1 Source";

export const loaded = (id: AssetId, state: SampleStatus = "ready"): SampleState => ({
  asset: id,
  state,
  bytes: 2048,
  broken_samples: 0,
});

/** Bass が音 `sample` を選んでいるプロジェクト。 */
export const song = (sample: AssetId | null = 40, sampler: Partial<Source> = {}): Project =>
  project({ tracks: [track({ devices: [samplerDevice(sample, sampler)] })], assets: [KICK, PAD] });

const withSample = (current: Project, sample: AssetId | null): Project => ({
  ...current,
  tracks: current.tracks.map((one) => ({
    ...one,
    devices: one.devices.map((device) => (device.kind === "instrument" ? { ...device, sample } : device)),
  })),
});

const chosenBy = (command: Command): AssetId | null | undefined => {
  if (command.type === "track_clear_sample") return null;
  return command.type === "track_set_sample" && typeof command.asset !== "number" ? command.asset.id : undefined;
};

/** 選んだ音は、すぐ読み込めたことにする。 */
export function samplerApp(request: Request, current: View) {
  const answer = chainApp(request, current);
  const sample = request.op === "dispatch" ? chosenBy(request.command) : undefined;
  if (sample === undefined || "kind" in answer) return answer;
  return {
    ...answer,
    project: withSample(current.project, sample),
    samples: sample === null ? [] : [loaded(sample)],
  };
}

/** Bass の音源の欄を開いた画面。`change` は、始まりの表示の変わるところ。 */
export async function openSampler(change: Partial<View> = {}) {
  serve(view({ project: song(), samples: [loaded(40)], ...change }));
  answering(samplerApp);
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass のデバイスチェーン" }));
  return user;
}

export const face = () => within(screen.getByRole("region", { name: `${SAMPLER} の音` }));
export const wave = () => face().getByRole("figure", { name: `${SAMPLER} の波形` });
/** 描かれている波形。まだ無ければ空。 */
export const shape = () => wave().querySelector(".wave-shape")?.getAttribute("d");
export const drawn = () =>
  waitFor(() => {
    expect(shape()).not.toBe("");
  });

/** 波形の上のハンドル。枠は 300 × 96 px (音は 2 秒)。 */
export function grip(name: string) {
  const handle = face().getByRole("slider", { name: `${SAMPLER} ${name}` });
  vi.spyOn(handle.parentElement ?? handle, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 300, 96));
  return handle;
}

/** 画面が、波形の絵を尋ねた回数。 */
export const outlinesAsked = () =>
  vi.mocked(api.execute).mock.calls.filter(([request]) => request.op === "sample_outline").length;
