// トラックのデバイスチェーンから、画面のトラックの帯 (TrackStrip) が動かすデバイスを取り出す。DOM に依存しない。
// 帯には、種類ごとに最初の 1 つだけが出る (チェーンの全部は、デバイスチェーンの欄: src/logic/devices.ts)。
import { CLIP_PARAMETERS, MIX_PARAMETERS, PARAMETERS } from "../parameters";
import type { ClipParam, Device, DeviceKind, ParamDescriptor, ParamId, Track } from "../types";

/** 種類 `K` のデバイス。画面は、デバイスを ID で指す (チェーンの中の番号は、CLI が並べ替えると別のデバイスを指す)。 */
export type Placed<K extends DeviceKind> = Extract<Device, { kind: K }>;

/** 種類ごとの、チェーンの中で最初のデバイス。その種類のデバイスがなければ、項目がない。 */
export interface Chain {
  instrument?: Placed<"instrument">;
  drive?: Placed<"drive">;
  crush?: Placed<"crush">;
  filter?: Placed<"filter">;
  gain?: Placed<"gain">;
}

export function chainOf(track: Track): Chain {
  const chain: Chain = {};
  for (const device of track.devices) {
    switch (device.kind) {
      case "instrument":
        chain.instrument ??= device;
        break;
      case "drive":
        chain.drive ??= device;
        break;
      case "crush":
        chain.crush ??= device;
        break;
      case "filter":
        chain.filter ??= device;
        break;
      case "gain":
        chain.gain ??= device;
        break;
      // ノートのデバイスと、EQ とそのほかのエフェクトは、帯には出さない (デバイスチェーンの欄で動かす)。
      case "eq":
      case "saturator":
      case "delay":
      case "reverb":
      case "chorus":
      case "compressor":
      case "limiter":
      case "scale":
      case "chord":
      case "arpeggiator":
        break;
      default:
        device satisfies never;
    }
  }
  return chain;
}

/** パラメータの決まり (Rust の表から生成されたもの: src/parameters.ts)。 */
export function descriptor(param: ParamId): ParamDescriptor {
  const found = PARAMETERS.find((parameter) => parameter.id === param);
  if (found === undefined) throw new Error(`no descriptor for ${param}`);
  return found;
}

/** オーディオクリップの数の値の、つまみでの名前。デバイスのパラメータと同じ名前 (`gain_db`) があるので、頭に付けて分ける。 */
export const CLIP_VALUES = {
  clip_gain_db: "gain_db",
  clip_transpose: "transpose",
  clip_fine: "fine",
  clip_fade_in_ms: "fade_in_ms",
  clip_fade_out_ms: "fade_out_ms",
  clip_loop_fade_ms: "loop_fade_ms",
} as const satisfies Readonly<Record<`clip_${ClipParam}`, ClipParam>>;

/** オーディオクリップの、ファイルの中の場所 (ファイルの長さを 1 とする割合) と、既定の場所。 */
const CLIP_PLACES = {
  clip_region_start: 0,
  clip_region_end: 1,
  clip_start: 0,
  clip_loop_start: 0,
  clip_loop_end: 1,
} as const;

export type ClipPlace = keyof typeof CLIP_PLACES;
export type ClipKnob = keyof typeof CLIP_VALUES | ClipPlace;
/** つまみで動かせる値: デバイスのパラメータと、センドの量と、ラックのマクロの位置 (`share`。0 から 1) と、オーディオクリップの値。 */
export type KnobParam = ParamId | "level_db" | "share" | ClipKnob;
/** 目盛りのある値: つまみの値と、ストリップのパン (帯の −/＋ とエンベロープで動く。つまみは、まだ無い)。 */
export type Gauged = KnobParam | "pan";

export const isClipValue = (name: string): name is keyof typeof CLIP_VALUES => Object.hasOwn(CLIP_VALUES, name);
export const isClipPlace = (name: string): name is ClipPlace => Object.hasOwn(CLIP_PLACES, name);
export const isClipKnob = (name: string): name is ClipKnob => isClipValue(name) || isClipPlace(name);
/** デバイスのパラメータか。 */
export const isDeviceParam = (param: Gauged): param is ParamId =>
  param !== "level_db" && param !== "share" && param !== "pan" && !isClipKnob(param);
/** オーディオクリップの欄に並べるつまみと、その短い名前。 */
export const CLIP_DIALS = Object.keys(CLIP_VALUES)
  .filter((name) => isClipValue(name))
  .map((knob) => ({ knob, caption: CLIP_PARAMETERS[CLIP_VALUES[knob]].label }));
/** オーディオクリップのつまみすべて。 */
export const CLIP_KNOBS: readonly ClipKnob[] = [
  ...CLIP_DIALS.map(({ knob }) => knob),
  ...Object.keys(CLIP_PLACES).filter((name) => isClipPlace(name)),
];

/** つまみの単位・目盛り・既定値。センドの量は、ストリップの音量と同じ (Rust の `Command::SendSet`。答え合わせ: src/test/sendLevels.test.ts)。 */
export function gaugeOf(param: Gauged): Pick<ParamDescriptor, "unit" | "scaling" | "default"> {
  if (param === "pan") return MIX_PARAMETERS.pan;
  if (param === "level_db") return MIX_PARAMETERS.volume_db;
  if (param === "share") return { unit: "none", scaling: "linear", default: 0 };
  if (isClipPlace(param)) return { unit: "none", scaling: "linear", default: CLIP_PLACES[param] };
  return isClipValue(param) ? CLIP_PARAMETERS[CLIP_VALUES[param]] : descriptor(param);
}

/** 数のパラメータの範囲 (選択肢のパラメータなら null)。 */
export function numberRange(param: Gauged): { min: number; max: number; off: number | null } | null {
  if (param === "level_db" || param === "pan") {
    const { min, max } = MIX_PARAMETERS[param === "pan" ? param : "volume_db"];
    return { min, max, off: null };
  }
  if (param === "share" || isClipPlace(param)) return { min: 0, max: 1, off: null };
  if (isClipValue(param)) {
    const { min, max } = CLIP_PARAMETERS[CLIP_VALUES[param]];
    return { min, max, off: null };
  }
  const { range } = descriptor(param);
  return "min" in range ? { min: range.min, max: range.max, off: range.off } : null;
}

/** `value` を、パラメータの範囲に収める。オフの値 (範囲の外にある 0 など) は、そのまま。 */
export function clamp(param: Gauged, value: number): number {
  const range = numberRange(param);
  if (range === null || value === range.off) return value;
  return Math.max(range.min, Math.min(range.max, value));
}
