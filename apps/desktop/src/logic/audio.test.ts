import { expect, test } from "vitest";
import { audioDevice, audioLost, audioReport, audioStatus, view } from "../test/fixtures";
import type { AudioEventKind, AudioFailure, AudioStatus } from "../types";
import {
  AUDIO_DEVICES,
  AUDIO_RESTART,
  audioSet,
  bufferChange,
  bufferOptions,
  chosenDevice,
  chosenValues,
  deviceChange,
  deviceOptions,
  followChange,
  followsDefault,
  indicatorText,
  isSilent,
  lastEventText,
  NO_AUDIO,
  rateChange,
  rateOptions,
  seeReport,
  seeStatus,
  stateText,
  type AudioSeen,
} from "./audio";

const report = audioReport();
const seen: AudioSeen = { status: report.status, devices: report.devices ?? [] };
const fixed = (id: string, extra: Partial<AudioStatus["settings"]> = {}): AudioSeen => ({
  ...seen,
  status: audioStatus({ settings: { device: { id }, sample_rate: "default", buffer: "default", ...extra } }),
});

test("the requests are the ones the CLI sends", () => {
  expect(AUDIO_DEVICES).toEqual({ op: "audio_devices" });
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
  // 答えに入っていた報告: 一覧が付いていれば、一覧も。状態が古くても、一覧は読んだもの。
  expect(seeReport(now, view().audio)).toBe(now);
  expect(seeReport(now, { status: older }).devices).toBe(seen.devices);
  const relisted = seeReport(now, { status: older, devices: [] });
  expect(relisted.status).toBe(newer);
  expect(relisted.devices).toEqual([]);
});

test("the device the settings point at is the default one or the fixed one", () => {
  expect(followsDefault(report.status)).toBe(true);
  expect(chosenDevice(seen)?.id).toBe("mock:a");
  expect(chosenDevice(fixed("mock:b"))?.id).toBe("mock:b");
  expect(chosenDevice(fixed("mock:gone"))).toBeUndefined();
  expect(chosenDevice(NO_AUDIO)).toBeUndefined();
  expect(chosenValues(seen)).toEqual({ device: "mock:a", rate: "default", buffer: "default" });
  expect(chosenValues(fixed("mock:b", { sample_rate: { hz: 96_000 }, buffer: { frames: 128 } }))).toEqual({
    device: "mock:b",
    rate: "96000",
    buffer: "128",
  });
  expect(chosenValues(NO_AUDIO)).toEqual({ device: "", rate: "default", buffer: "default" });
  // 一覧にまだ既定がなくても、開いている流れのデバイスを指す。
  expect(chosenValues({ status: report.status, devices: [] }).device).toBe("mock:a");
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

// レビュー (#90): 1 項目ずつ送っていたので、固定した B (96 kHz) を抜かれ、48 kHz だけの A が残ると、画面からは戻せなかった
// (デバイスを替えるとレートで断られ、レートを直すとデバイスで断られる)。
test("every choice is one change carrying device, rate and buffer together", () => {
  expect(deviceChange(seen, "mock:b")).toEqual({ device: { id: "mock:b" }, sample_rate: "default", buffer: "default" });
  expect(rateChange(seen, "96000")).toEqual({ device: "default", sample_rate: { hz: 96_000 }, buffer: "default" });
  expect(rateChange(seen, "default")).toEqual({ device: "default", sample_rate: "default", buffer: "default" });
  expect(bufferChange(seen, "256")).toEqual({ device: "default", sample_rate: "default", buffer: { frames: 256 } });
  // ほかの項目は、いまの設定のまま運ぶ。
  const tuned = fixed("mock:b", { sample_rate: { hz: 96_000 }, buffer: { frames: 128 } });
  expect(rateChange(tuned, "44100")).toEqual({
    device: { id: "mock:b" },
    sample_rate: { hz: 44_100 },
    buffer: { frames: 128 },
  });
  expect(bufferChange(tuned, "default")).toEqual({
    device: { id: "mock:b" },
    sample_rate: { hz: 96_000 },
    buffer: "default",
  });
  expect(deviceChange(tuned, "mock:a")).toEqual({
    device: { id: "mock:a" },
    sample_rate: { hz: 96_000 },
    buffer: { frames: 128 },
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
    status: {
      ...audioLost(),
      settings: { device: { id: "mock:b" }, sample_rate: { hz: 96_000 }, buffer: { frames: 128 } },
    },
    devices: [audioDevice({ is_default: true, sample_rates: [48_000], buffer_frames: null })],
  };
  const recovered = { sample_rate: "default", buffer: "default" };
  expect(deviceChange(only48, "mock:a")).toEqual({ device: { id: "mock:a" }, ...recovered });
  expect(followChange(only48)).toEqual({ device: "default", ...recovered });
  expect(audioSet(deviceChange(only48, "mock:a") ?? {})).toEqual({
    op: "audio_set",
    device: { id: "mock:a" },
    ...recovered,
  });
  // バッファだけが範囲の外。レートは、そのまま。
  const narrow: AudioSeen = {
    ...only48,
    devices: [audioDevice({ is_default: true, buffer_frames: { min: 256, max: 512 } })],
  };
  expect(deviceChange(narrow, "mock:a")).toEqual({
    device: { id: "mock:a" },
    sample_rate: { hz: 96_000 },
    buffer: "default",
  });
  // 行き先のデバイスが一覧に無ければ、何を受け付けるか分からない: 選んだとおりに送る (アプリが、種類つきで断る)。
  expect(rateChange(only48, "44100")).toEqual({
    device: { id: "mock:b" },
    sample_rate: { hz: 44_100 },
    buffer: { frames: 128 },
  });
});

test("the follow-default toggle fixes the current device or goes back to following", () => {
  expect(followChange(seen)).toEqual({ device: { id: "mock:a" }, sample_rate: "default", buffer: "default" });
  expect(followChange(fixed("mock:b", { sample_rate: { hz: 96_000 } }))).toEqual({
    device: "default",
    sample_rate: { hz: 96_000 },
    buffer: "default",
  });
  expect(followChange(NO_AUDIO)).toBeNull();
  // 指すデバイスが無ければ、固定できない。
  const nothing: AudioSeen = { status: audioStatus({ stream: null }), devices: [] };
  expect(followChange(nothing)).toBeNull();
});

test("the indicator and the state line say whether sound comes out", () => {
  expect(indicatorText(null)).toBe("audio …");
  expect(indicatorText(report.status)).toBe("audio 48k");
  expect(
    indicatorText(
      audioStatus({
        stream: {
          ...seen.devices[0],
          device: "x",
          name: "x",
          follows_default: false,
          sample_rate: 44_100,
          channels: 2,
          buffer_frames: null,
        },
      }),
    ),
  ).toBe("audio 44.1k");
  expect(indicatorText(audioLost())).toBe("audio ✕");
  expect(indicatorText({ ...audioLost(), state: "stopped" })).toBe("audio —");
  expect([null, report.status, audioLost()].map((status) => isSilent(status))).toEqual([false, false, true]);
  expect(stateText(null)).toBe("読み込み中…");
  expect(stateText(report.status)).toBe("動作中 · Speakers · 48000 Hz · 2 ch · 512 フレーム");
  expect(stateText(audioStatus({ stream: null }))).toBe("動作中");
  expect(stateText(audioLost())).toBe("失敗: デバイスが見つかりません · 開き直し 2/6");
  expect(stateText({ ...audioLost(), retry: null })).toBe("失敗: デバイスが見つかりません");
  expect(stateText({ ...audioLost(), state: "stopped" })).toBe("停止");
});

test("every failure and every event has its own words", () => {
  const failures: AudioFailure[] = ["device_lost", "no_device", "unsupported", "open_failed", "invalidated"];
  const told = failures.map((reason) => stateText({ ...audioLost(), state: "failed", reason, retry: null }));
  expect(new Set(told).size).toBe(failures.length);
  const kinds: AudioEventKind[] = [
    "started",
    "reconfigured",
    "restarted",
    "device_lost",
    "default_changed",
    "rate_changed",
    "recovered",
    "setting_unavailable",
    "open_failed",
    "gave_up",
    "preferences_reset",
    "preferences_not_saved",
  ];
  const texts = kinds.map((kind) => lastEventText(audioStatus({ events: [{ serial: 1, kind }] })));
  expect(new Set(texts).size).toBe(kinds.length);
  expect(lastEventText(report.status)).toBe("開きました");
  expect(lastEventText(audioLost())).toBe("デバイスがいなくなりました");
  expect(lastEventText(audioStatus({ events: [] }))).toBeNull();
  expect(lastEventText(null)).toBeNull();
});
