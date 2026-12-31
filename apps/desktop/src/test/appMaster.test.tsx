// マスターのデバイスチェーンの欄: トラックの欄と同じ部品で、マスターを指す Command を送る。
import { screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { Device, Meter, Track } from "../types";
import { answering, renderApp, requests, sent, serve, tellMeters } from "./appHarness";
import { chainApp, order, panel } from "./chainHarness";
import { compressorDevice, limiterDevice } from "./deviceFixtures";
import { clip, playhead, project, track, view } from "./fixtures";
import { summariesOf } from "./summary";

vi.mock(import("../api"));

const OPEN = "Master のデバイスチェーン";
const silent: Meter = { peak_db: [null, null], rms_db: [null, null], samples_over_0db: 0, samples_not_finite: 0 };

async function openMaster(devices: Device[] = [], clips: Track["clips"] = [null, null]) {
  const tracks = [track({ clips }), track({ id: 11, name: "Kick" })];
  serve(view({ project: project({ tracks, master: { volume_db: 0, devices } }) }));
  answering(chainApp);
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: OPEN }));
  return user;
}

test("the master opens the same panel without a routing face, and closes it", async () => {
  const user = await openMaster();
  expect(panel().getByText("Master")).toBeTruthy();
  expect(panel().queryByRole("button", { name: "行き先の面" })).toBeNull();
  expect(screen.getByRole("button", { name: OPEN }).getAttribute("aria-pressed")).toBe("true");
  await user.click(panel().getByRole("button", { name: "マスターの欄を閉じる" }));
  expect(screen.queryByRole("region", { name: "デバイスチェーン" })).toBeNull();
});

test("a device is added to the master, bypassed and removed there", async () => {
  const user = await openMaster([limiterDevice()]);
  await user.selectOptions(panel().getByRole("combobox", { name: "デバイスを足す" }), "saturator");
  expect(sent()).toEqual({ type: "device_insert", track: "master", position: 2, kind: "saturator" });
  expect(order()).toEqual(["1 Limiter", "2 Saturator"]);
  await user.click(panel().getByRole("button", { name: "Master 1 Limiter をバイパスする" }));
  expect(sent()).toEqual({ type: "device_set_bypass", track: "master", device: { id: 1009 }, bypassed: true });
  await user.click(panel().getByRole("button", { name: "Master 1 Limiter を消す" }));
  await user.click(panel().getByRole("button", { name: "Yes" }));
  expect(sent()).toEqual({ type: "device_remove", track: "master", device: { id: 1009 } });
  expect(order()).toEqual(["1 Saturator"]);
});

test("the limiter on the master shows its reduction, and a compressor there takes any track as its key", async () => {
  const user = await openMaster([compressorDevice(), limiterDevice()]);
  const reduction = panel().getByRole("figure", { name: "Master 2 Limiter が下げている量" });
  await tellMeters({
    tracks: [],
    master: silent,
    reductions: [{ device: 1009, reduction_db: 6, key_wait_frames: 0 }],
  });
  expect(reduction.textContent).toBe("-6.0 dB");
  await user.selectOptions(panel().getByRole("combobox", { name: "Master 1 Compressor の鍵" }), "11");
  expect(sent()).toEqual({ type: "device_set_key", track: "master", device: { id: 1008 }, source: { id: 11 } });
});

// マスターの LFO を描く欄はまだない。つまみは決めた値のままで、動かして送るのも、その値から。
test("a master that LFOs sway shows and steps the values that were set", async () => {
  const targets = [
    { target: { type: "track_mix", param: "volume_db" }, depth: 0.5 },
    { target: { type: "device_param", device: 1009, param: "lim_ceiling_db" }, depth: -0.5 },
  ] as const;
  const lfo = { id: 40, shape: "sine", rate: { beats: 1 }, phase: 0.25, seed: 1, targets: [...targets] } as const;
  const master = {
    volume_db: -6,
    devices: [limiterDevice({ lim_ceiling_db: -3 })],
    lfos: [{ ...lfo, targets: [...targets] }],
  };
  serve(view({ project: project({ tracks: [track()], master }), playhead: playhead({ beats: 1.5 }) }));
  answering(chainApp);
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: OPEN }));
  expect(
    panel()
      .getByRole("slider", { name: /Ceiling/u })
      .getAttribute("aria-valuenow"),
  ).toBe("-3");
  const before = requests().length;
  await user.click(screen.getByRole("button", { name: "マスターの音量を上げる" }));
  expect(requests()).toHaveLength(before + 1);
  expect(sent()).toEqual({ type: "master_set_volume", volume_db: -5 });
});

test("choosing a clip leaves the panel of the master open", async () => {
  const user = await openMaster([limiterDevice()], summariesOf([clip({ name: "Riff" }), null]));
  await user.click(screen.getByRole("button", { name: "Bass シーン1 Riff" }));
  expect(screen.getByRole("button", { name: "長さ ×2" })).toBeTruthy();
  expect(panel().getByText("Master")).toBeTruthy();
  expect(order()).toEqual(["1 Limiter"]);
});

const readout = () => screen.queryByRole("button", { name: "マスターの大きさを測り直す" });

test("the loudness of the master is shown while a stream runs, and a click measures it anew", async () => {
  serve();
  const user = await renderApp();
  const loudness = {
    momentary_lufs: -9,
    short_term_lufs: -10.04,
    integrated_lufs: -11.5,
    true_peak_db: 0.3,
    missing_ms: 0,
  };
  const meters = { tracks: [], master: silent, reductions: [] };
  await tellMeters(meters);
  expect(readout()).toBeNull();
  await tellMeters({ ...meters, loudness });
  expect(readout()?.textContent).toBe("S -10.0I -11.5TP 0.3");
  expect(readout()?.querySelector(".hot")?.textContent).toBe("TP 0.3");
  await tellMeters({ ...meters, loudness: { ...loudness, missing_ms: 100 } });
  expect(readout()?.textContent).toBe("S -10.0I -11.5*TP 0.3*");
  await user.click(screen.getByRole("button", { name: "マスターの大きさを測り直す" }));
  expect(requests()).toEqual([{ op: "meter_reset" }]);
  expect(await screen.findByText("$ aoto --live meter-reset")).toBeDefined();
});
