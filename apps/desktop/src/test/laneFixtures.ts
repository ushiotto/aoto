// エンベロープの欄のテスト用のクリップとレーン。先は、新しいトラック (ID 10) のフィルターの Cutoff。
import { laneOf, type Lane } from "../logic/lane";
import { laneKey } from "../logic/laneValues";
import type { EnvelopePoint, Envelope, ParamValue, PointShape, Track, Override } from "../types";
import { bus, clip, project, track } from "./fixtures";

export { laneKey } from "../logic/laneValues";
export { wholeOf, withClips } from "./summary";

export const CUTOFF: Override["target"] = { type: "device_param", device: 1004, param: "cutoff_hz" };
export const FILTER: Override["target"] = { type: "device_param", device: 1004, param: "filter" };
/** 「オフ」のある、線の引ける先。 */
export const RATE: Override["target"] = { type: "device_param", device: 1003, param: "crush_rate_hz" };
export const VOLUME: Override["target"] = { type: "track_mix", param: "volume_db" };
export const PAN: Override["target"] = { type: "track_mix", param: "pan" };
export const SEND: Override["target"] = { type: "send_level", to: 20 };
export const CUTOFF_KEY = "device_param/id:1004/cutoff_hz";

export const at = (beat: number, value: ParamValue, shape: PointShape = "linear"): EnvelopePoint => ({
  beat,
  value,
  shape,
});

/** 4 拍のクリップ 1 つのトラックと、センドの先。 */
export function drawn(envelopes: Envelope[], { length = 4, ...rest }: Partial<Track> & { length?: number } = {}) {
  const own = clip({ length_beats: length, ...(envelopes.length > 0 ? { envelopes } : {}) });
  const sends = [{ to: 20, level_db: -12, pre: false }];
  return project({ tracks: [track({ filter: "lowpass", sends, clips: [own, null], ...rest }), bus("return")] });
}

/** `target` の線が `points` の、開いているレーン。点がなければ、エンベロープのないレーン。 */
export function laneFor(target: Envelope["target"], points: EnvelopePoint[] = [], length = 4): Lane {
  const song = drawn(points.length > 0 ? [{ target, points }] : [], { length });
  const [own] = song.tracks;
  const { open } = song;
  const lane = own && open ? laneOf(song, own, open, laneKey(target)) : null;
  if (lane === null) throw new Error("the target must be on the track");
  return lane;
}
