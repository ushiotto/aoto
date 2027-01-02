// 線が動かしているかもしれない値を、1 刻み動かす操作: いまの値は、鳴っている値。しまってある値から動かすと、音が跳ぶ。
import type { DeviceId, MacroId, MapTarget, Project, SceneId, TrackId } from "../types";
import type { Intent } from "./action";

interface Id<T> {
  id: T;
}
/** 線の先になる、ストリップの値。 */
type StripTarget = Extract<
  MapTarget<Id<TrackId>, Id<DeviceId>, Id<SceneId>, Id<MacroId>>,
  { type: "device_param" | "track_mix" | "master_volume" }
>;

/** ストリップの − / ＋。`stepped` は、いまの値を中身から読む。`of` を線が動かしていれば、その値を、鳴っている値にした中身を渡す ({@link withHeardAt})。 */
export interface Stepped {
  stepped: Intent;
  of: StripTarget;
}

/** 鳴っている値は、線の途中の細かい値なので、送る値に長い小数が残らないように丸める。 */
const short = (value: number) => Math.round(value * 100) / 100;

/** `project` の `of` の値を、鳴っている値 `heard` にしたもの。 */
export function withHeardAt(project: Project, of: StripTarget, heard: number): Project {
  const value = short(heard);
  if (of.type === "master_volume") return { ...project, master: { ...project.master, volume_db: value } };
  const tracks = project.tracks.map((track) => {
    if (typeof of.track !== "object" || track.id !== of.track.id) return track;
    if (of.type === "track_mix") return { ...track, strip: { ...track.strip, [of.param]: value } };
    const devices = track.devices.map((own) => (own.id === of.device.id ? { ...own, [of.param]: value } : own));
    return { ...track, devices };
  });
  return { ...project, tracks };
}
