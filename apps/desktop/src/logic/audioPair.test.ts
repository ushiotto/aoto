import { expect, test } from "vitest";
import { audioDevice, audioStatus } from "../test/fixtures";
import type { AudioStatus } from "../types";
import {
  bufferChange,
  chosenValues,
  deviceChange,
  NO_AUDIO,
  pairChange,
  pairLocked,
  pairOptions,
  pairsOf,
  seeListing,
  seeStatus,
  type AudioSeen,
} from "./audio";
import { lastEventText, stateText } from "./audioText";

/** 動いている流れ。 */
const RUNNING = { device: "mock:a", name: "Speakers", follows_default: true, sample_rate: 48_000, buffer_frames: null };
const settings = (pair: AudioStatus["settings"]["pair"]): AudioStatus["settings"] => ({
  device: "default",
  sample_rate: "default",
  buffer: "default",
  pair,
});
/** `channels` チャンネルの既定のデバイスで、`pair` を選んである。 */
const wide = (channels: number, pair: AudioStatus["settings"]["pair"] = "1/2"): AudioSeen => ({
  ...NO_AUDIO,
  status: audioStatus({ settings: settings(pair) }),
  devices: [audioDevice({ is_default: true, channels }), audioDevice({ id: "mock:b", name: "Interface" })],
  listed: 1,
});

test("the pairs of a device come from its channel count, and a last single channel is not one", () => {
  expect([0, 1, 2, 3, 4, 6, 8].map((channels) => pairsOf(audioDevice({ channels })).join(" "))).toEqual([
    "",
    "",
    "1/2",
    "1/2",
    "1/2 3/4",
    "1/2 3/4 5/6",
    "1/2 3/4 5/6 7/8",
  ]);
  expect(pairsOf(audioDevice({ channels: 32 })).at(-1)).toBe("31/32");
});

test("the selector offers the pairs of the device, and says why there is nothing to choose", () => {
  expect(pairOptions(wide(4))).toEqual([
    { value: "1/2", label: "1/2" },
    { value: "3/4", label: "3/4" },
  ]);
  expect(pairLocked(wide(4))).toBeNull();
  expect(chosenValues(wide(4, "3/4")).pair).toBe("3/4");
  // 選べるものが 1 つしかないデバイス。選んである組が無くなっていても、それを出す (どこにあったかを忘れない)。
  expect(pairOptions(wide(2))).toEqual([{ value: "1/2", label: "1/2" }]);
  expect(pairOptions(wide(1))).toEqual([{ value: "1/2", label: "1/2" }]);
  expect(pairOptions(wide(3, "3/4")).at(-1)).toEqual({ value: "3/4", label: "3/4 (いまは無い)" });
  expect([1, 2, 3].map((channels) => pairLocked(wide(channels)))).toEqual([
    "1 ch なので左右の平均",
    "2 ch なので 1/2 だけ",
    "3 ch なので 1/2 だけ",
  ]);
  expect(pairLocked(NO_AUDIO)).toBe("デバイスが一覧にない");
});

test("choosing a pair is one change carrying every setting, and only a pair on offer is sent", () => {
  const all = { device: "default", sample_rate: "default", buffer: "default" };
  expect(pairChange(wide(8), "7/8")).toEqual({ ...all, pair: "7/8" });
  expect(pairChange(wide(8, "7/8"), "1/2")).toEqual({ ...all, pair: "1/2" });
  for (const value of ["9/10", "2/3", "", "default"]) expect(pairChange(wide(8), value)).toBeNull();
  expect(pairChange(NO_AUDIO, "1/2")).toBeNull();
  // ほかの項目を替えても、組はそのまま。行き先のデバイスに無い組は、同じ依頼の中で 1/2 に戻す。
  expect(bufferChange(wide(8, "3/4"), "256")).toEqual({ ...all, buffer: { frames: 256 }, pair: "3/4" });
  expect(deviceChange(wide(8, "3/4"), "mock:b")).toEqual({ ...all, device: { id: "mock:b" }, pair: "1/2" });
  // 行き先が一覧に無ければ、そのまま送る (アプリが、種類つきで断る)。
  expect(deviceChange(wide(8, "3/4"), "mock:gone")).toEqual({ ...all, device: { id: "mock:gone" }, pair: "3/4" });
});

/** `channels` チャンネルのデバイスで、`chosen` を選んであり、`pair` に出ているときの行。 */
const line = (channels: number, pair: "1/2" | "3/4" | null, chosen: "1/2" | "3/4") =>
  stateText(audioStatus({ stream: { ...RUNNING, channels, pair }, settings: settings(chosen) }));

test("the state line says which pair is really in use, and the chosen one when they differ", () => {
  expect(line(4, "3/4", "3/4")).toBe("動作中 · Speakers · 48000 Hz · 4 ch · 出力 3/4");
  expect(line(2, "1/2", "3/4")).toBe("動作中 · Speakers · 48000 Hz · 2 ch · 出力 1/2 (選択は 3/4)");
  expect(line(1, null, "1/2")).toBe("動作中 · Speakers · 48000 Hz · 1 ch · 左右の平均");
  expect(line(1, null, "3/4")).toBe("動作中 · Speakers · 48000 Hz · 1 ch · 左右の平均 (選択は 3/4)");
  const fellBack = audioStatus({ events: [{ serial: 2, kind: "setting_unavailable" }] });
  expect(lastEventText(fellBack)).toContain("出力チャンネル");
});

test("a late answer brings back neither an older pair nor the pairs of an older list", () => {
  const now = seeStatus(wide(8), audioStatus({ serial: 5, settings: settings("5/6") }));
  const late = seeStatus(now, audioStatus({ serial: 4, settings: settings("3/4") }));
  expect(chosenValues(late).pair).toBe("5/6");
  const listed = seeListing(late, { ticket: 3, devices: [audioDevice({ is_default: true, channels: 6 })], inputs: [] });
  const older = seeListing(listed, { ticket: 2, devices: [audioDevice({ is_default: true })], inputs: [] });
  expect(pairOptions(older).map((option) => option.value)).toEqual(["1/2", "3/4", "5/6"]);
  expect(pairLocked(older)).toBeNull();
});
