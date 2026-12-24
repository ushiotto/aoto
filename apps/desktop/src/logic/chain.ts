// トラックのデバイスチェーンから、画面のトラックの帯 (TrackStrip) が動かすデバイスを取り出す。DOM に依存しない。
// 帯には、種類ごとに最初の 1 つだけが出る (デバイスの並べ替え・追加・削除は、いまは CLI だけ: src/cliOnly.ts)。
import { PARAMETERS } from "../parameters";
import type { Device, DeviceKind, ParamDescriptor, ParamId, Track } from "../types";

/** 種類 `K` のデバイスと、チェーンの中の番号 (1 始まり。CLI の DEVICE と同じ)。 */
export type Placed<K extends DeviceKind> = Extract<Device, { kind: K }> & { position: number };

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
  track.devices.forEach((device, index) => {
    const position = index + 1;
    switch (device.kind) {
      case "instrument":
        chain.instrument ??= { ...device, position };
        break;
      case "drive":
        chain.drive ??= { ...device, position };
        break;
      case "crush":
        chain.crush ??= { ...device, position };
        break;
      case "filter":
        chain.filter ??= { ...device, position };
        break;
      case "gain":
        chain.gain ??= { ...device, position };
        break;
      default:
        device satisfies never;
    }
  });
  return chain;
}

/** パラメータの決まり (Rust の表から生成されたもの: src/parameters.ts)。 */
export function descriptor(param: ParamId): ParamDescriptor {
  const found = PARAMETERS.find((parameter) => parameter.id === param);
  if (found === undefined) throw new Error(`no descriptor for ${param}`);
  return found;
}

/** 数のパラメータの範囲 (選択肢のパラメータなら null)。 */
export function numberRange(param: ParamId): { min: number; max: number; off: number | null } | null {
  const { range } = descriptor(param);
  return "min" in range ? { min: range.min, max: range.max, off: range.off } : null;
}

/** `value` を、パラメータの範囲に収める。オフの値 (範囲の外にある 0 など) は、そのまま。 */
export function clamp(param: ParamId, value: number): number {
  const range = numberRange(param);
  if (range === null || value === range.off) return value;
  return Math.max(range.min, Math.min(range.max, value));
}
