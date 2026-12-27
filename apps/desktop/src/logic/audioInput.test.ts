import { expect, test } from "vitest";
import { audioReport, audioStatus } from "../test/fixtures";
import type { InputSettings } from "../types";
import { NO_AUDIO, type AudioSeen } from "./audio";
import {
  channelsOf,
  chosenInputValues,
  inputChannelOptions,
  inputChannelsChange,
  inputDeviceChange,
  inputOptions,
  offsetChange,
  offsetOn,
  parseOffset,
} from "./audioInput";

const { inputs = [] } = audioReport();
const having = (input: Partial<InputSettings> = {}): AudioSeen => {
  const { settings } = audioStatus();
  const chosen: InputSettings = { device: "default", channels: "1", offset_frames: 0, ...input };
  return { ...NO_AUDIO, inputs, status: audioStatus({ settings: { ...settings, input: chosen } }) };
};
const values = (options: readonly { value: string }[]) => options.map(({ value }) => value);

test("the default input and every device can be chosen, and one that is gone stays in the list", () => {
  expect(inputOptions(having())).toEqual([
    { value: "default", label: "既定 (Mic)" },
    { value: "mock:mic", label: "Mic" },
    { value: "mock:line", label: "Interface" },
  ]);
  expect(inputOptions({ ...having(), inputs: [] })[0]?.label).toBe("既定 (いまは無い)");
  expect(inputOptions(having({ device: { id: "mock:gone" } })).at(-1)).toEqual({
    value: "mock:gone",
    label: "mock:gone (見つかりません)",
  });
});

test("one channel or two neighbours can be chosen, whatever the device has", () => {
  expect(channelsOf({ channels: 1 })).toEqual(["1"]);
  expect(channelsOf({ channels: 3 })).toEqual(["1", "2", "3", "1/2", "2/3"]);
  expect(values(inputChannelOptions(having()))).toEqual(["1"]);
  expect(inputChannelOptions(having({ device: { id: "mock:line" }, channels: "3/4" })).at(-1)?.label).toBe(
    "3/4 (ステレオ)",
  );
  expect(inputChannelOptions(having({ channels: "2" })).at(-1)).toEqual({ value: "2", label: "2 (いまは無い)" });
});

test("a change writes the input alone, so the output stream stays as it is", () => {
  expect(inputDeviceChange(having(), "mock:line")).toEqual({ input: { device: { id: "mock:line" } } });
  expect(inputChannelsChange(having(), "2")).toEqual({ input: { channels: "2" } });
  expect(offsetChange(having(), -128)).toEqual({ input: { offset_frames: -128 } });
  // 既定のままの設定は、書かれずに届く。まだ状態を読んでいないのとは違う。
  expect(offsetChange({ ...NO_AUDIO, status: audioStatus() }, 1)).toEqual({ input: { offset_frames: 1 } });
  expect(offsetChange(NO_AUDIO, 1)).toBeNull();
});

test("moving to a device without the chosen channels goes back to channel 1 in the same request", () => {
  const stereo = having({ device: { id: "mock:line" }, channels: "3/4" });
  expect(inputDeviceChange(stereo, "mock:mic")).toEqual({ input: { device: { id: "mock:mic" }, channels: "1" } });
  expect(inputDeviceChange(stereo, "default")).toEqual({ input: { device: "default", channels: "1" } });
  // 一覧に無い行き先のことは分からない。アプリが決める。
  expect(inputDeviceChange(stereo, "mock:gone")).toEqual({ input: { device: { id: "mock:gone" } } });
});

test("the values on screen are the settings, and the offset is read as a signed whole number", () => {
  expect(chosenInputValues(NO_AUDIO)).toEqual({ device: "default", channels: "1", offset: "0" });
  expect(chosenInputValues(having({ device: { id: "mock:line" }, channels: "2/3", offset_frames: -64 }))).toEqual({
    device: "mock:line",
    channels: "2/3",
    offset: "-64",
  });
  expect([" 128 ", "-64", "−64", "+5"].map((text) => parseOffset(text))).toEqual([128, -64, -64, 5]);
  expect(["", "1.5", "a", "1 2", "--3"].map((text) => parseOffset(text))).toEqual([null, null, null, null, null]);
});

test("an offset is about the device and the rate it was typed for", () => {
  const line = { device: { id: "mock:line" } } as const;
  const { settings } = audioStatus();
  const faster = { ...having(), status: audioStatus({ settings: { ...settings, sample_rate: { hz: 96_000 } } }) };
  const all = [having(), having(line), having({ ...line, offset_frames: 3 }), faster];
  expect(new Set(all.map((seen) => offsetOn(seen))).size).toBe(4);
  expect(offsetOn(having({ ...line, channels: "2" }))).toBe(offsetOn(having(line)));
});
