// 曲の時間の線の持ち主: トラック (リターン・グループも) か、マスター。線の欄も Command も、どちらかを区別しない。
import type { Project, Track } from "../types";
import type { HostId } from "./slots";

/** 線の持ち主。`Track` は、そのままこれになる。マスターには、パンもセンドも配置もない。 */
export interface LineHost extends Pick<Track, "name" | "devices" | "sends" | "lines" | "song"> {
  id: HostId;
  strip: Pick<Track["strip"], "volume_db"> & Partial<Pick<Track["strip"], "pan">>;
}

const masterOf = ({ master: { volume_db, devices, lines = [] } }: Project): LineHost => ({
  id: "master",
  name: "Master",
  devices,
  sends: [],
  lines,
  strip: { volume_db },
});

/** 線を持てるもののすべて。マスターが最後。 */
export const lineHostsOf = (project: Project): readonly LineHost[] => [...project.tracks, masterOf(project)];

/** `id` の持ち主。もう無ければ undefined (マスターは、いつもある)。 */
export const findLineHost = (project: Project, id: HostId | null | undefined): LineHost | undefined =>
  lineHostsOf(project).find((host) => host.id === id);

/** 選ぶ欄の `value` から、持ち主の名前へ。 */
export const hostIdFrom = (value: string): HostId => (value === "master" ? value : Number(value));
