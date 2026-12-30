// デバイスチェーンの欄で使う、デバイスの一覧・部品の並び・Command。DOM に依存しない。
import { CHAIN_PARTS, CHOICES, LATENCY_FRAMES, PARAMETERS } from "../parameters";
import type {
  Device,
  DeviceId,
  DeviceKind,
  Instrument,
  Pad,
  ParamDescriptor,
  ParamId,
  ParamValue,
  Project,
} from "../types";
import type { Intent, IntentCommand, ScreenCommand } from "./action";
import { findHost, hostsOf, pointAt, type ChainHost } from "./host";
import { canSit } from "./racks";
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
  chorus: "Chorus",
  compressor: "Compressor",
  limiter: "Limiter",
  scale: "Scale",
  chord: "Chord",
  arpeggiator: "Arpeggiator",
};

/** `kind` のデバイスが持つパラメータ (表の順)。ドラムのパッドだけが持つものは、入らない。 */
export const paramsOf = (kind: DeviceKind): readonly ParamDescriptor[] =>
  PARAMETERS.filter((parameter) => parameter.device === kind && parameter.pads !== "only");

/** 表にある種類のうち、チェーンの `part` に入るもの。 */
const kindsIn = (part: "notes" | "audio"): readonly DeviceKind[] =>
  Array.from(new Set(PARAMETERS.map((parameter) => parameter.device))).filter((kind) => CHAIN_PARTS[kind] === part);

/** 音源のうしろに挿せる種類 (音を加工する)。 */
export const EFFECT_KINDS = kindsIn("audio");
/** 音源の前に挿せる種類 (ノートを加工する)。音源のないチェーン (リターン・グループ・マスター) には挿せない。 */
export const NOTE_KINDS = kindsIn("notes");

/** `host` に足せる種類を、欄に並べる順にまとめたもの。 */
export const kindsFor = (host: ChainHost): readonly { label: string; kinds: readonly DeviceKind[] }[] => [
  ...(host.role === "track" ? [{ label: "ノート (音源の前)", kinds: NOTE_KINDS }] : []),
  { label: host.role === "track" ? "音 (音源のうしろ)" : "音", kinds: EFFECT_KINDS },
];

/** 読み上げの名前: どのトラック (かマスター) の、何番めの、どのデバイスか (`Bass 6 EQ`)。 */
export const nameOf = (host: ChainHost, device: Device): string =>
  `${host.name} ${host.devices.indexOf(device) + 1} ${KIND_NAMES[device.kind]}`;

/** EQ のデバイスか。 */
export const isEq = (device: Device): device is Extract<Device, { kind: "eq" }> => device.kind === "eq";

/** 音源か。音源は、消す・動かす・バイパスすることができない。 */
export const isSource = (device: Device): boolean => device.kind === "instrument";

/** `device` (ドラムのパッドも同じ) のパラメータ `param` の、いまの値。その種類に無いパラメータなら undefined。 */
export function valueOf(device: Device | Pad, param: ParamId): ParamValue | undefined {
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

/** シンセの、設定の名前の頭。 */
const SYNTHS = [
  ["fm_", "fm"],
  ["wt_", "wavetable"],
  ["an_", "analog"],
] as const;
/** シンセも使う、サンプラーと同じパラメータ (音量の包絡と大きさ)。 */
const SHARED_BY_SYNTHS: ReadonlySet<ParamId> = new Set([
  "smp_attack_ms",
  "smp_decay_ms",
  "smp_sustain",
  "smp_release_ms",
  "smp_gain_db",
]);

/** 音源のパラメータのうち、いま選んである音源に効くもの。ほかの音源のものは出さない。 */
export function applies(device: Pick<Device, "kind"> & { instrument?: Instrument }, param: ParamId): boolean {
  const owner = SYNTHS.find(([prefix]) => param.startsWith(prefix));
  if (owner !== undefined) return device.instrument === owner[1];
  if (!param.startsWith("smp_")) return true;
  const isSynth = SYNTHS.some(([, name]) => device.instrument === name);
  return device.instrument === "sampler" || (isSynth && SHARED_BY_SYNTHS.has(param));
}

/** 行の頭にあるパラメータの名前。 */
const headOf = (row: ParamRow): string => row.choice?.label ?? row.numbers[0]?.label ?? "";

/**
 * そのデバイスの部品を、表の順のまま行にまとめる。名前が「前にあるパラメータの名前 + 何か」のもの (EQ のバンドの
 * 周波数・ゲイン・Q、コードの足す音の強さ) は、そのパラメータの行に入り、ほかは 1 つで 1 行になる。
 */
export const rowsOf = (device: Pick<Device, "kind"> & { instrument?: Instrument }): ParamRow[] =>
  rowsFrom(paramsOf(device.kind).filter(({ id }) => applies(device, id)));
/** ドラムのパッドの部品の行。 */
export const padRows = (): ParamRow[] => rowsFrom(PARAMETERS.filter(({ pads }) => pads !== "never"));

/** 1 行に並べる値の数。これより多いと、名前と値が幅に入らない。 */
const ABREAST = 4;

function rowsFrom(parameters: readonly ParamDescriptor[]): ParamRow[] {
  const rows: (ParamRow & { numbers: Dial[] })[] = [];
  for (const parameter of parameters) {
    const { id, label } = parameter;
    if ("choices" in parameter.range) {
      rows.push({ key: id, choice: parameter, numbers: [] });
      continue;
    }
    const owner = rows.findLast((row) => label.startsWith(`${headOf(row)} `));
    const caption = owner ? label.slice(headOf(owner).length + 1) : label;
    if (owner) owner.numbers.push({ param: id, label, caption });
    else rows.push({ key: id, choice: null, numbers: [{ param: id, label, caption }] });
  }
  return rows.flatMap((row) => folded(row));
}

/** 並びきらない行は、はじめの 2 つ (値と、その動く幅) と、残り (包絡) に分ける。 */
function folded(row: ParamRow): ParamRow[] {
  const rest = row.numbers.slice(2);
  const [first] = rest;
  if (first === undefined || row.numbers.length <= ABREAST) return [row];
  return [
    { ...row, numbers: row.numbers.slice(0, 2) },
    { key: first.param, choice: null, numbers: rest },
  ];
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

/** デバイスのパラメータ 1 つを、決まった値にする。どの音でも同じ意味のものなら、部品がそのまま渡せる。 */
export const setParam = <P extends ParamId>(host: ChainHost, device: Device, param: P, value: ParamValue) => ({
  type: "device_set_param" as const,
  track: pointAt(host.id),
  device: { id: device.id },
  param,
  value,
});

/** `kind` の入る部分が、チェーンのどこからどこまでか (1 始まり)。ノートのデバイスは音源の前、エフェクトは音源のうしろ。 */
function placesFor(devices: readonly Device[], kind: DeviceKind): { first: number; last: number } {
  const own = devices.filter((device) => CHAIN_PARTS[device.kind] === CHAIN_PARTS[kind]).length;
  const first = CHAIN_PARTS[kind] === "audio" ? devices.length - own + 1 : 1;
  return { first, last: first + own - 1 };
}

/** デバイスを、その種類が入る部分 (音源の前か、うしろ) のいちばんうしろに挿す。 */
export const insertDevice =
  (host: ChainHost, kind: DeviceKind): Intent =>
  (project) => {
    const now = findHost(project, host.id);
    return now === undefined
      ? null
      : { type: "device_insert", track: pointAt(now.id), position: placesFor(now.devices, kind).last + 1, kind };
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

/** デバイスを、チェーンの `position` 番め (1 始まり) へ動かす。動かないなら・音源かラックの境を越えるなら・端の外なら、null。 */
function moveTo(host: ChainHost, device: Device, position: number): IntentCommand | null {
  const now = host.devices.indexOf(device) + 1;
  const { first, last } = placesFor(host.devices, device.kind);
  if (isSource(device) || position === now || position < first || position > last) return null;
  if (!canSit(host, device.id, position)) return null;
  return { type: "device_move", track: pointAt(host.id), device: { id: device.id }, position };
}

/** デバイスを、1 つ前 (-1)・1 つうしろ (1) へ動かす。ラックの中のものは、自分のチェーンの中で。外のものは、ラックを 1 つのものとして飛び越える。 */
export const shiftDevice =
  (id: DeviceId, direction: Direction): Intent =>
  (project) => {
    const found = findDevice(project, id);
    if (found === null) return null;
    const { host, device } = found;
    let position = host.devices.indexOf(device) + 1 + direction;
    while (position > 0 && position <= host.devices.length && !canSit(host, device.id, position)) position += direction;
    return moveTo(host, device, position);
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
