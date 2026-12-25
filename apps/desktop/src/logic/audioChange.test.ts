import { expect, test } from "vitest";
import { audioDevice, audioLost, audioReport, audioStatus } from "../test/fixtures";
import type { AudioStatus } from "../types";
import { bufferChange, deviceChange, followChange, NO_AUDIO, rateChange, type AudioSeen } from "./audio";

const report = audioReport();
const seen: AudioSeen = { ...NO_AUDIO, status: report.status, devices: report.devices ?? [], listed: 1 };
const fixed = (id: string, extra: Partial<AudioStatus["settings"]> = {}): AudioSeen => ({
  ...seen,
  status: audioStatus({
    settings: { device: { id }, sample_rate: "default", buffer: "default", pair: "1/2", ...extra },
  }),
});

// レビュー (#90): 1 項目ずつ送っていたので、固定した B (96 kHz) を抜かれ、48 kHz だけの A が残ると、画面からは戻せなかった
// (デバイスを替えるとレートで断られ、レートを直すとデバイスで断られる)。
test("every choice is one change carrying device, rate and buffer together", () => {
  expect(deviceChange(seen, "mock:b")).toEqual({
    device: { id: "mock:b" },
    sample_rate: "default",
    buffer: "default",
    pair: "1/2",
  });
  expect(rateChange(seen, "96000")).toEqual({
    device: "default",
    sample_rate: { hz: 96_000 },
    buffer: "default",
    pair: "1/2",
  });
  expect(rateChange(seen, "default")).toEqual({
    device: "default",
    sample_rate: "default",
    buffer: "default",
    pair: "1/2",
  });
  expect(bufferChange(seen, "256")).toEqual({
    device: "default",
    sample_rate: "default",
    buffer: { frames: 256 },
    pair: "1/2",
  });
  // ほかの項目は、いまの設定のまま運ぶ。
  const tuned = fixed("mock:b", { sample_rate: { hz: 96_000 }, buffer: { frames: 128 } });
  expect(rateChange(tuned, "44100")).toEqual({
    device: { id: "mock:b" },
    sample_rate: { hz: 44_100 },
    buffer: { frames: 128 },
    pair: "1/2",
  });
  expect(bufferChange(tuned, "default")).toEqual({
    device: { id: "mock:b" },
    sample_rate: { hz: 96_000 },
    buffer: "default",
    pair: "1/2",
  });
  expect(deviceChange(tuned, "mock:a")).toEqual({
    device: { id: "mock:a" },
    sample_rate: { hz: 96_000 },
    buffer: { frames: 128 },
    pair: "1/2",
  });
  // まだ状態を読んでいなければ、送るものが無い。
  expect([deviceChange(NO_AUDIO, "mock:a"), rateChange(NO_AUDIO, "48000"), bufferChange(NO_AUDIO, "64")]).toEqual([
    null,
    null,
    null,
  ]);
});

test("what the target device does not take goes back to default in the same change", () => {
  // 固定した B (96 kHz、128 フレーム) が抜かれ、48 kHz だけ・バッファを選べない A が残った。
  const only48: AudioSeen = {
    ...NO_AUDIO,
    status: {
      ...audioLost(),
      settings: { device: { id: "mock:b" }, sample_rate: { hz: 96_000 }, buffer: { frames: 128 }, pair: "1/2" },
    },
    devices: [audioDevice({ is_default: true, sample_rates: [48_000], buffer_frames: null })],
  };
  const recovered = { sample_rate: "default", buffer: "default", pair: "1/2" };
  expect(deviceChange(only48, "mock:a")).toEqual({ device: { id: "mock:a" }, ...recovered });
  expect(followChange(only48)).toEqual({ device: "default", ...recovered });
  // バッファだけが範囲の外。レートは、そのまま。
  const narrow: AudioSeen = {
    ...only48,
    devices: [audioDevice({ is_default: true, buffer_frames: { min: 256, max: 512 } })],
  };
  expect(deviceChange(narrow, "mock:a")).toEqual({
    device: { id: "mock:a" },
    sample_rate: { hz: 96_000 },
    buffer: "default",
    pair: "1/2",
  });
  // 行き先のデバイスが一覧に無ければ、何を受け付けるか分からない: 選んだとおりに送る (アプリが、種類つきで断る)。
  expect(rateChange(only48, "44100")).toEqual({
    device: { id: "mock:b" },
    sample_rate: { hz: 44_100 },
    buffer: { frames: 128 },
    pair: "1/2",
  });
});

test("the follow-default toggle fixes the current device or goes back to following", () => {
  expect(followChange(seen)).toEqual({
    device: { id: "mock:a" },
    sample_rate: "default",
    buffer: "default",
    pair: "1/2",
  });
  expect(followChange(fixed("mock:b", { sample_rate: { hz: 96_000 } }))).toEqual({
    device: "default",
    sample_rate: { hz: 96_000 },
    buffer: "default",
    pair: "1/2",
  });
  expect(followChange(NO_AUDIO)).toBeNull();
  // 指すデバイスが無ければ、固定できない。
  const nothing: AudioSeen = { ...NO_AUDIO, status: audioStatus({ stream: null }) };
  expect(followChange(nothing)).toBeNull();
});
