// 曲の時間の線と LFO の持ち主: トラック (リターン・グループも) か、マスター。線の欄も LFO の段も Command も、どちらかを区別しない。
import type { Project, Track } from "../types";
import type { HostId } from "./slots";

/** 線と LFO の持ち主。`Track` は、そのままこれになる。マスターには、パンもセンドも配置もない。 */
export interface LineHost extends Pick<Track, "name" | "devices" | "racks" | "sends" | "lines" | "song" | "lfos"> {
  id: HostId;
  strip: Pick<Track["strip"], "volume_db"> & Partial<Pick<Track["strip"], "pan">>;
}

const masterOf = ({ master: { volume_db, devices, racks = [], lines = [], lfos = [] } }: Project): LineHost => ({
  id: "master",
  name: "Master",
  devices,
  racks,
  sends: [],
  lines,
  lfos,
  strip: { volume_db },
});

/** 線と LFO を持てるもののすべて。マスターが最後。 */
export const lineHostsOf = (project: Project): readonly LineHost[] => [...project.tracks, masterOf(project)];

/** `id` の持ち主。もう無ければ undefined (マスターは、いつもある)。 */
export const findLineHost = (project: Project, id: HostId | null | undefined): LineHost | undefined =>
  lineHostsOf(project).find((host) => host.id === id);

/** 選ぶ欄の `value` から、持ち主の名前へ。 */
export const hostIdFrom = (value: string): HostId => (value === "master" ? value : Number(value));
