// トラックのデバイスチェーンから、画面のトラックの帯 (TrackStrip) が動かすデバイスを取り出す。DOM に依存しない。
// 帯には、種類ごとに最初の 1 つだけが出る (チェーンの全部は、デバイスチェーンの欄: src/logic/devices.ts)。
import { MIX_PARAMETERS, PARAMETERS } from "../parameters";
import type { Device, DeviceKind, ParamDescriptor, ParamId, Track } from "../types";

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

/** つまみで動かせる値: デバイスのパラメータと、センドの量。 */
export type KnobParam = ParamId | "level_db";

/** つまみの単位・目盛り・既定値。センドの量は、ストリップの音量と同じ (Rust の `Command::SendSet`)。 */
export const gaugeOf = (param: KnobParam): Pick<ParamDescriptor, "unit" | "scaling" | "default"> =>
  param === "level_db" ? MIX_PARAMETERS.volume_db : descriptor(param);

/** 数のパラメータの範囲 (選択肢のパラメータなら null)。 */
export function numberRange(param: KnobParam): { min: number; max: number; off: number | null } | null {
  if (param === "level_db") {
    const { min, max } = MIX_PARAMETERS.volume_db;
    return { min, max, off: null };
  }
  const { range } = descriptor(param);
  return "min" in range ? { min: range.min, max: range.max, off: range.off } : null;
}

/** `value` を、パラメータの範囲に収める。オフの値 (範囲の外にある 0 など) は、そのまま。 */
export function clamp(param: KnobParam, value: number): number {
  const range = numberRange(param);
  if (range === null || value === range.off) return value;
  return Math.max(range.min, Math.min(range.max, value));
}
