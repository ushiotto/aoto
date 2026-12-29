// ドラムのトラックとパッドの、テスト用の中身。
import type { AssetId, Instrument, Pad, Track } from "../types";
import { track } from "./fixtures";
import { SAMPLER, samplerDevice } from "./samplerFixture";

/** ノート `note` のパッド。 */
export const padOn = (id: number, note: number, sample: AssetId | null, overrides: Partial<Pad> = {}): Pad => ({
  ...SAMPLER,
  id,
  name: "",
  note,
  low: 1,
  high: 127,
  sample,
  pad_pan: 0,
  pad_mute: "disabled",
  pad_choke: 0,
  ...overrides,
});

/** `pads` を持つトラック (ID 10)。音源は、書かなければドラム。 */
export const drumTrack = (pads: Pad[], instrument: Instrument = "drums"): Track =>
  track({ id: 10, name: "Drums", devices: [{ ...samplerDevice(null), instrument }], pads });
