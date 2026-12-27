// 録音に使う入力の設定 (入力デバイス・チャンネル・ずらし) の、依頼の組み立てと選択肢。React にも Tauri にも依存しない。
// 選んでも、入力は開かない: 開くのは録音のあいだだけで、マイクの使用を尋ねるのも、そのとき (macOS)。
import type { AudioChange, InputChange, InputDevice, InputSettings } from "../types";
import { DEFAULT, type AudioSeen, type Option } from "./audio";

/** 録音に使う入力の設定。書かれていなければ (既定のまま) か、まだ状態を読んでいなければ null。 */
const inputOf = ({ status }: AudioSeen): InputSettings | null => status?.settings.input ?? null;

/** 設定が指している入力デバイス (一覧にあれば)。 */
function chosenInput(seen: AudioSeen): InputDevice | undefined {
  const device = inputOf(seen)?.device ?? DEFAULT;
  return seen.inputs.find((listed) => (device === DEFAULT ? listed.is_default : listed.id === device.id));
}

/** 入力デバイスの選択肢: 既定についていく、と、つながっているもの。選んであるものが抜かれていても、残す。 */
export function inputOptions(seen: AudioSeen): Option[] {
  const device = inputOf(seen)?.device ?? DEFAULT;
  const following = seen.inputs.find((listed) => listed.is_default);
  const options = [
    { value: DEFAULT, label: following === undefined ? "既定 (いまは無い)" : `既定 (${following.name})` },
    ...seen.inputs.map(({ id, name }) => ({ value: id, label: name })),
  ];
  return device === DEFAULT || options.some(({ value }) => value === device.id)
    ? options
    : [...options, { value: device.id, label: `${device.id} (見つかりません)` }];
}

/** デバイスで選べるチャンネル: 1 つずつ (モノラル) と、隣り合う 2 つ (ステレオ)。 */
export const channelsOf = ({ channels }: Pick<InputDevice, "channels">): string[] => [
  ...Array.from({ length: channels }, (_, index) => String(index + 1)),
  ...Array.from({ length: Math.max(0, channels - 1) }, (_, index) => `${index + 1}/${index + 2}`),
];

const kindOf = (channels: string): string => (channels.includes("/") ? "ステレオ" : "モノラル");

/** チャンネルの選択肢。選んであるものがデバイスに無くても、残す。 */
export function inputChannelOptions(seen: AudioSeen): Option[] {
  const device = chosenInput(seen);
  const there = device === undefined ? [] : channelsOf(device);
  const options = there.map((value) => ({ value, label: `${value} (${kindOf(value)})` }));
  const { channels } = inputOf(seen) ?? { channels: "1" };
  return there.includes(channels) ? options : [...options, { value: channels, label: `${channels} (いまは無い)` }];
}

/** いまの設定を、選択肢の値にしたもの。 */
export function chosenInputValues(seen: AudioSeen): { device: string; channels: string; offset: string } {
  const input = inputOf(seen);
  const device = input?.device ?? DEFAULT;
  return {
    device: device === DEFAULT ? DEFAULT : device.id,
    channels: input?.channels ?? "1",
    offset: String(input?.offset_frames ?? 0),
  };
}

/** ずらしの欄が、何についてのものか: フレームの長さはレートで、遅れはデバイスで変わる。 */
export function offsetOn(seen: AudioSeen): string {
  const { device, offset } = chosenInputValues(seen);
  return JSON.stringify([offset, device, chosenInput(seen)?.id, seen.status?.settings.sample_rate]);
}

/** 入力の設定だけの変更。出力の設定は書かない (いまのまま。流れも開き直さない)。 */
const inputChange = (seen: AudioSeen, input: InputChange): AudioChange | null =>
  seen.status === null ? null : { input };

/**
 * 入力デバイスを選んだ。行き先に無いチャンネルを選んであれば、同じ依頼の中で 1 に戻す (1 項目ずつでは、どの順でも断られる)。
 * 行き先が一覧に無ければ、分からないので、そのまま送る (アプリが断る)。
 */
export function inputDeviceChange(seen: AudioSeen, value: string): AudioChange | null {
  const target = seen.inputs.find((listed) => (value === DEFAULT ? listed.is_default : listed.id === value));
  const { channels } = inputOf(seen) ?? { channels: "1" };
  const fits = target === undefined || channelsOf(target).includes(channels);
  return inputChange(seen, {
    device: value === DEFAULT ? DEFAULT : { id: value },
    ...(fits ? {} : { channels: "1" }),
  });
}

/** 録るチャンネルを選んだ。 */
export const inputChannelsChange = (seen: AudioSeen, channels: string): AudioChange | null =>
  inputChange(seen, { channels });

/** ずらしの欄に書いたフレーム数 (符号つきの整数)。読めなければ null。範囲は、アプリが確かめる。 */
export function parseOffset(text: string): number | null {
  const typed = text.trim().replace("−", "-");
  return /^[+-]?\d{1,9}$/u.test(typed) ? Number(typed) : null;
}

/** ずらしを書いた。 */
export const offsetChange = (seen: AudioSeen, frames: number): AudioChange | null =>
  inputChange(seen, { offset_frames: frames });
