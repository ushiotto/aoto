import { expect, test } from "vitest";
import { audioDevice, audioReport, audioStatus, view } from "../test/fixtures";
import type { AudioStatus } from "../types";
import {
  AUDIO_DEVICES,
  AUDIO_RESTART,
  AUDIO_STATUS,
  audioSet,
  bufferOptions,
  chosenDevice,
  chosenValues,
  deviceOptions,
  followsDefault,
  NO_AUDIO,
  rateOptions,
  seeReport,
  seeStatus,
  type AudioSeen,
} from "./audio";

const report = audioReport();
const seen: AudioSeen = { ...NO_AUDIO, status: report.status, devices: report.devices ?? [], listed: 1 };
const fixed = (id: string, extra: Partial<AudioStatus["settings"]> = {}): AudioSeen => ({
  ...seen,
  status: audioStatus({
    settings: { device: { id }, sample_rate: "default", buffer: "default", pair: "1/2", ...extra },
  }),
});

test("the requests are the ones the CLI sends", () => {
  expect(AUDIO_DEVICES).toEqual({ op: "audio_devices" });
  expect(AUDIO_STATUS).toEqual({ op: "audio_status" });
  expect(AUDIO_RESTART).toEqual({ op: "audio_restart" });
  expect(audioSet({ sample_rate: { hz: 96_000 } })).toEqual({ op: "audio_set", sample_rate: { hz: 96_000 } });
  expect(audioSet({ device: "default", buffer: { frames: 256 } })).toEqual({
    op: "audio_set",
    device: "default",
    buffer: { frames: 256 },
  });
});

test("a status older than the one on screen is not taken, whichever way it arrived", () => {
  const newer = audioStatus({ serial: 5, xruns: 2 });
  const older = audioStatus({ serial: 4 });
  const now = seeStatus(seen, newer);
  expect(now.status).toBe(newer);
  expect(seeStatus(now, older)).toBe(now);
  // 同じ番号は、同じ状態。採っても変わらない。
  expect(seeStatus(now, audioStatus({ serial: 5, xruns: 2 })).status).toEqual(newer);
  expect(seeStatus(NO_AUDIO, older).status).toBe(older);
  // 答えに入っていた報告からは、状態だけを採る (一覧は、読んだ順で決める)。
  expect(seeReport(now, view().audio)).toBe(now);
  expect(seeReport(now, { status: older, devices: [] })).toBe(now);
  expect(seeReport(seen, { status: newer, devices: [] })).toEqual(now);
});

test("the device the settings point at is the default one or the fixed one", () => {
  expect(followsDefault(report.status)).toBe(true);
  expect(chosenDevice(seen)?.id).toBe("mock:a");
  expect(chosenDevice(fixed("mock:b"))?.id).toBe("mock:b");
  expect(chosenDevice(fixed("mock:gone"))).toBeUndefined();
  expect(chosenDevice(NO_AUDIO)).toBeUndefined();
  expect(chosenValues(seen)).toEqual({ device: "mock:a", rate: "default", buffer: "default", pair: "1/2" });
  expect(chosenValues(fixed("mock:b", { sample_rate: { hz: 96_000 }, buffer: { frames: 128 } }))).toEqual({
    device: "mock:b",
    rate: "96000",
    buffer: "128",
    pair: "1/2",
  });
  expect(chosenValues(NO_AUDIO)).toEqual({ device: "", rate: "default", buffer: "default", pair: "1/2" });
  // 一覧にまだ既定がなくても、開いている流れのデバイスを指す。
  expect(chosenValues({ ...NO_AUDIO, status: report.status }).device).toBe("mock:a");
});

test("the options come from the device list, and a chosen value that is gone stays selectable", () => {
  expect(deviceOptions(seen)).toEqual([
    { value: "mock:a", label: "Speakers (既定)" },
    { value: "mock:b", label: "Interface" },
  ]);
  expect(deviceOptions(fixed("mock:gone")).at(-1)).toEqual({ value: "mock:gone", label: "mock:gone (見つかりません)" });
  expect(rateOptions(seen)).toEqual([
    { value: "default", label: "既定 (48000 Hz)" },
    { value: "44100", label: "44100 Hz" },
    { value: "48000", label: "48000 Hz" },
    { value: "96000", label: "96000 Hz" },
  ]);
  expect(rateOptions(fixed("mock:b")).at(0)).toEqual({ value: "default", label: "既定 (44100 Hz)" });
  // 選んであるレートを、いまのデバイスが受け付けなくても、選択肢には残る (数の順)。
  expect(rateOptions(fixed("mock:b", { sample_rate: { hz: 88_200 } })).map((option) => option.value)).toEqual([
    "default",
    "44100",
    "48000",
    "88200",
    "96000",
  ]);
  expect(rateOptions(fixed("mock:gone"))).toEqual([{ value: "default", label: "既定" }]);
  expect(bufferOptions(seen).map((option) => option.value)).toEqual([
    "default",
    "64",
    "128",
    "256",
    "512",
    "1024",
    "2048",
  ]);
  expect(bufferOptions(seen).at(1)).toEqual({ value: "64", label: "64 フレーム" });
  const narrow: AudioSeen = {
    ...seen,
    devices: [audioDevice({ is_default: true, buffer_frames: { min: 100, max: 300 } })],
  };
  expect(bufferOptions(narrow).map((option) => option.value)).toEqual(["default", "128", "256"]);
  const silent: AudioSeen = { ...seen, devices: [audioDevice({ is_default: true, buffer_frames: null })] };
  expect(bufferOptions(silent)).toEqual([{ value: "default", label: "既定" }]);
  expect(bufferOptions(fixed("mock:gone", { buffer: { frames: 480 } })).map((option) => option.value)).toEqual([
    "default",
    "480",
  ]);
});
