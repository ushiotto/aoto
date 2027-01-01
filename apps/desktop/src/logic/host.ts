// デバイスのチェーンの持ち主: トラック (リターン・グループも) か、マスター。欄・つまみ・Command は、どちらかを区別しない。
import type { Device, Host, Pad, Project, Rack, Track, TrackId, TrackRole } from "../types";
import type { HostId } from "./slots";

/** チェーンの持ち主。`Track` は、そのままこれになる。 */
export interface ChainHost extends Partial<Pick<Track, "clips" | "song" | "lines">> {
  id: HostId;
  name: string;
  role: TrackRole | "master";
  devices: readonly Device[];
  /** 並列のチェーンの表。なければ、ラックはない。 */
  racks?: readonly Rack[];
  /** ドラムのパッド。マスターとバスにはない。 */
  pads?: readonly Pad[];
}

export const masterOf = (project: Project): ChainHost => ({
  id: "master",
  name: "Master",
  role: "master",
  devices: project.master.devices,
  racks: project.master.racks ?? [],
  lines: project.master.lines ?? [],
});

/** すべてのチェーンの持ち主。マスターが最後。 */
export const hostsOf = (project: Project): readonly ChainHost[] => [...project.tracks, masterOf(project)];

/** `id` の持ち主。もう無ければ undefined (マスターは、いつもある)。 */
export const findHost = (project: Project, id: HostId): ChainHost | undefined =>
  hostsOf(project).find((host) => host.id === id);

/** Command での指し方。 */
export const pointAt = (id: HostId): Host<{ id: TrackId }> => (id === "master" ? id : { id });

/** Command の指し方から、持ち主の名前へ。 */
export const hostIdOf = (at: Host<{ id: TrackId }>): HostId => (at === "master" ? at : at.id);
