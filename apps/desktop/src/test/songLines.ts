// 先のつまみが、ほかのトラックに無い線のある配置。
import type { ClipId, Project } from "../types";

/** `song` の、クリップ `clip` に、このトラックにしかないつまみの線を付ける。 */
export function withLine(song: Project, clip: ClipId): Project {
  const lined = structuredClone(song);
  const all = lined.tracks.flatMap((track) => track.song?.placements ?? []);
  for (const own of all.filter((one) => one.clip.id === clip))
    own.clip.lines = [{ type: "device_param", device: 9999, param: "gain_db" }];
  return lined;
}
