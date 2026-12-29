// つまみやキーの対象の名前: デバイス、ドラムのパッド、センド、ラックと、そのチェーンとマクロ、オーディオクリップ。文書の中で 1 つに決まる。
import type { ClipId, DeviceId, MacroId, PadId, RackChainId, RackId, TrackId } from "../types";

/** センドの名前 (`send:<送り元>:<宛先>`)。宛先 1 つにつき、センドは 1 つ。 */
export type SendKey = `send:${TrackId}:${TrackId}`;

/** オーディオクリップの名前。 */
export type ClipKey = `clip:${ClipId}`;

/** ラックの名前。つまみは持たず、見出しにフォーカスのあるとき、キーで動かす対象になる。 */
export type RackKey = `rack:${RackId}`;

/** ラックのチェーンの名前。 */
export type ChainKey = `chain:${RackChainId}`;

/** ラックのマクロの名前。 */
export type MacroKey = `macro:${MacroId}`;

/** ドラムのパッドの名前。 */
export type PadKey = `pad:${PadId}`;

/** つまみの持ち主。文書の中で 1 つに決まる。 */
export type Owner = DeviceId | SendKey | RackKey | ChainKey | MacroKey | ClipKey | PadKey;

export const clipKey = (clip: ClipId): ClipKey => `clip:${clip}`;
/** `owner` がオーディオクリップなら、その ID。 */
export function clipOwner(owner: Owner): ClipId | null {
  const { id } = /^clip:(?<id>\d+)$/u.exec(String(owner))?.groups ?? {};
  return id === undefined ? null : Number(id);
}

export const padKey = (pad: PadId): PadKey => `pad:${pad}`;
/** `owner` がドラムのパッドなら、その ID。 */
export function padOwner(owner: Owner): PadId | null {
  const { id } = /^pad:(?<id>\d+)$/u.exec(String(owner))?.groups ?? {};
  return id === undefined ? null : Number(id);
}

export const rackKey = (rack: RackId): RackKey => `rack:${rack}`;
/** `owner` がラックなら、その ID。 */
export function rackOwner(owner: Owner): RackId | null {
  const { id } = /^rack:(?<id>\d+)$/u.exec(String(owner))?.groups ?? {};
  return id === undefined ? null : Number(id);
}

export const chainKey = (chain: RackChainId): ChainKey => `chain:${chain}`;
export const macroKey = (macro: MacroId): MacroKey => `macro:${macro}`;

export const sendKey = (from: TrackId, to: TrackId): SendKey => `send:${from}:${to}`;

/** 属性などに書いた持ち主の名前を読む。持ち主の名前でなければ null。 */
export function parseOwner(text: string): Owner | null {
  if (/^\d+$/u.test(text)) return Number(text);
  const { clip } = /^clip:(?<clip>\d+)$/u.exec(text)?.groups ?? {};
  if (clip !== undefined) return clipKey(Number(clip));
  const { pad } = /^pad:(?<pad>\d+)$/u.exec(text)?.groups ?? {};
  if (pad !== undefined) return padKey(Number(pad));
  const { rack } = /^rack:(?<rack>\d+)$/u.exec(text)?.groups ?? {};
  if (rack !== undefined) return rackKey(Number(rack));
  const { chain } = /^chain:(?<chain>\d+)$/u.exec(text)?.groups ?? {};
  if (chain !== undefined) return chainKey(Number(chain));
  const { macro } = /^macro:(?<macro>\d+)$/u.exec(text)?.groups ?? {};
  if (macro !== undefined) return macroKey(Number(macro));
  const { from, to } = /^send:(?<from>\d+):(?<to>\d+)$/u.exec(text)?.groups ?? {};
  return from === undefined || to === undefined ? null : sendKey(Number(from), Number(to));
}
