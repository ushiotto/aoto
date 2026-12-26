// デバイスチェーンの欄で使う、デバイスの一覧・部品の並び・Command。DOM に依存しない。
import { CHOICES, LATENCY_FRAMES, PARAMETERS } from "../parameters";
import type { Device, DeviceId, DeviceKind, Instrument, ParamDescriptor, ParamId, ParamValue, Project } from "../types";
import type { Intent, IntentCommand, ScreenCommand } from "./action";
import { findHost, hostsOf, pointAt, type ChainHost } from "./host";
import type { Direction } from "./trackCommands";

export type { ChainHost } from "./host";

/** 種類の名前。種類を足したら、ここにも足す (足すまで型が通らない)。 */
export const KIND_NAMES: Readonly<Record<DeviceKind, string>> = {
  instrument: "Source",
  drive: "Drive",
  crush: "Crush",
  filter: "Filter",
  gain: "Gain",
  eq: "EQ",
  saturator: "Saturator",
  delay: "Delay",
  reverb: "Reverb",
  compressor: "Compressor",
  limiter: "Limiter",
};

/** 挿せる種類: 表にあるもののうち、音源 (先頭に 1 つ、いつもある) を除いたもの。 */
export const EFFECT_KINDS: readonly DeviceKind[] = Array.from(
  new Set(PARAMETERS.map((parameter) => parameter.device)),
).filter((kind) => kind !== "instrument");

/** 読み上げの名前: どのトラック (かマスター) の、何番めの、どのデバイスか (`Bass 6 EQ`)。 */
export const nameOf = (host: ChainHost, device: Device): string =>
  `${host.name} ${host.devices.indexOf(device) + 1} ${KIND_NAMES[device.kind]}`;

/** EQ のデバイスか。 */
export const isEq = (device: Device): device is Extract<Device, { kind: "eq" }> => device.kind === "eq";

/** 音源か。音源は、消す・動かす・バイパスすることができない。 */
export const isSource = (device: Device): boolean => device.kind === "instrument";

/** `device` のパラメータ `param` の、いまの値。その種類に無いパラメータなら undefined。 */
export function valueOf(device: Device, param: ParamId): ParamValue | undefined {
  const fields: Readonly<Record<string, unknown>> = device;
  const value = fields[param];
  if (typeof value === "number") return value;
  const choices: readonly ParamValue[] = param in CHOICES ? choicesOf(param) : [];
  return choices.find((choice) => choice === value);
}

/** 選ぶパラメータの、選べる値。数のパラメータなら空。 */
export function choicesOf(param: ParamId): readonly Exclude<ParamValue, number>[] {
  const { range } = PARAMETERS.find((parameter) => parameter.id === param) ?? {};
  return range !== undefined && "choices" in range ? range.choices.filter((choice) => typeof choice !== "number") : [];
}

/** 部品の並びの 1 行: 頭に、選ぶパラメータ (あれば)、続けて数のパラメータ。 */
export interface ParamRow {
  key: string;
  choice: ParamDescriptor | null;
  numbers: readonly Dial[];
}
/** 数のパラメータ 1 つと、行の中での短い名前 (`Low shelf` の行の `Low shelf freq` は `freq`)。 */
export interface Dial {
  param: ParamId;
  label: string;
  caption: string;
}

/** 音源のパラメータのうち、いま選んである音源に効くもの。サンプラーのものは、サンプラーのときだけ出す。 */
const applies = (device: Pick<Device, "kind"> & { instrument?: Instrument }, param: ParamId): boolean =>
  !param.startsWith("smp_") || device.instrument === "sampler";

/**
 * そのデバイスの部品を、表の順のまま行にまとめる。名前が「選ぶパラメータの名前 + 何か」のもの (EQ のバンドの
 * 周波数・ゲイン・Q) は、そのパラメータの行に入り、ほかは 1 つで 1 行になる。
 */
export function rowsOf(device: Pick<Device, "kind"> & { instrument?: Instrument }): ParamRow[] {
  const rows: (ParamRow & { numbers: Dial[] })[] = [];
  for (const parameter of PARAMETERS.filter(
    (candidate) => candidate.device === device.kind && applies(device, candidate.id),
  )) {
    const { id, label } = parameter;
    if ("choices" in parameter.range) {
      rows.push({ key: id, choice: parameter, numbers: [] });
      continue;
    }
    const owner = rows.findLast(({ choice }) => choice !== null && label.startsWith(`${choice.label} `));
    const caption = owner?.choice ? label.slice(owner.choice.label.length + 1) : label;
    if (owner) owner.numbers.push({ param: id, label, caption });
    else rows.push({ key: id, choice: null, numbers: [{ param: id, label, caption }] });
  }
  return rows;
}

/**
 * デバイスの遅れの表示 (`遅れ 38 フレーム (0.79 ms)`)。遅れない種類なら null。鍵の音を `wait` フレーム待っていれば、足した長さと、
 * そのうちの待っているぶん (`遅れ 110 フレーム (2.29 ms、うち鍵待ち 38)`)。
 */
export function latencyText(kind: DeviceKind, rate: number, wait = 0): string | null {
  const { frames: fixed, ms } = LATENCY_FRAMES[kind];
  const frames = fixed + Math.ceil((ms * rate) / 1000) + wait;
  const waiting = wait === 0 ? "" : `、うち鍵待ち ${wait}`;
  return frames === 0 ? null : `遅れ ${frames} フレーム (${((frames / rate) * 1000).toFixed(2)} ms${waiting})`;
}

/** `project` の中の、デバイス `id` と、それが入っているチェーンの持ち主。もう無ければ null。 */
export function findDevice(project: Project, id: DeviceId): { host: ChainHost; device: Device } | null {
  for (const host of hostsOf(project)) {
    const device = host.devices.find((candidate) => candidate.id === id);
    if (device) return { host, device };
  }
  return null;
}

/** 開いておくデバイス: 選んだもの。選んでいない・もう無いなら、最初のエフェクト (無ければ音源)。 */
export function openDevice(devices: readonly Device[], chosen: DeviceId | null): Device | undefined {
  return devices.find((device) => device.id === chosen) ?? devices.find((device) => !isSource(device)) ?? devices.at(0);
}

/** `before` (足す前にあったもの) のあとで現れたデバイス。まだなら undefined。 */
export const arrived = (before: readonly DeviceId[], devices: readonly Device[]): Device | undefined =>
  devices.find((device) => !before.includes(device.id));

/** `id` の隣のデバイス (うしろ、なければ前)。`id` を消したあと、フォーカスを移す先。 */
export function neighbourOf(devices: readonly Device[], id: DeviceId): DeviceId | null {
  const at = devices.findIndex((device) => device.id === id);
  return at === -1 ? null : ((devices[at + 1] ?? devices[at - 1])?.id ?? null);
}

/** デバイスのパラメータ 1 つを、決まった値にする。どの音でも同じ意味のものなら、部品がそのまま渡せる。 */
export const setParam = <P extends ParamId>(host: ChainHost, device: Device, param: P, value: ParamValue) => ({
  type: "device_set_param" as const,
  track: pointAt(host.id),
  device: { id: device.id },
  param,
  value,
});

/** デバイスを、チェーンのいちばんうしろに挿す。 */
export const insertDevice =
  (host: ChainHost, kind: DeviceKind): Intent =>
  (project) => {
    const now = findHost(project, host.id);
    return now === undefined
      ? null
      : { type: "device_insert", track: pointAt(now.id), position: now.devices.length + 1, kind };
  };

export const removeDevice = (host: ChainHost, device: Device): ScreenCommand => ({
  type: "device_remove",
  track: pointAt(host.id),
  device: { id: device.id },
});

/** バイパスを切り替える。いまの値を裏返すので、続けて 2 度押せば元に戻る。 */
export const toggleBypass =
  (id: DeviceId): Intent =>
  (project) => {
    const found = findDevice(project, id);
    if (found === null) return null;
    const { host, device } = found;
    return {
      type: "device_set_bypass",
      track: pointAt(host.id),
      device: { id: device.id },
      bypassed: !device.bypassed,
    };
  };

/** デバイスを、チェーンの `position` 番め (1 始まり) へ動かす。動かないなら・音源の前や端の外なら、null。 */
function moveTo(host: ChainHost, device: Device, position: number): IntentCommand | null {
  const now = host.devices.indexOf(device) + 1;
  const first = host.role === "track" ? 2 : 1;
  if (isSource(device) || position === now || position < first || position > host.devices.length) return null;
  return { type: "device_move", track: pointAt(host.id), device: { id: device.id }, position };
}

/** デバイスを、チェーンの中で 1 つ前 (-1)・1 つうしろ (1) へ動かす。 */
export const shiftDevice =
  (id: DeviceId, direction: Direction): Intent =>
  (project) => {
    const found = findDevice(project, id);
    return found && moveTo(found.host, found.device, found.host.devices.indexOf(found.device) + 1 + direction);
  };

/** デバイスを、`before` のすぐ前へ動かす (null なら、いちばんうしろへ)。どちらかがもう無ければ、何も送らない。 */
export const moveDevice =
  (id: DeviceId, before: DeviceId | null): Intent =>
  (project) => {
    const found = findDevice(project, id);
    if (found === null) return null;
    const others = found.host.devices.filter((device) => device.id !== id);
    const at = before === null ? others.length : others.findIndex((device) => device.id === before);
    return at === -1 ? null : moveTo(found.host, found.device, at + 1);
  };
