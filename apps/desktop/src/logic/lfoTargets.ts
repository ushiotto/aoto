// LFO の先: どれを選べて、もう動かしているものは、どう見せるか。DOM に依存しない。
import type { Device, Lfo, Project } from "../types";
import { applies } from "./devices";
import { laneKey, partIn, storedIn, UNUSED, valuesOf } from "./laneValues";
import { scaleOf, type KnobTarget } from "./laneScale";
import { depthOf } from "./lfo";
import { byNote, swaysWithNotes } from "./lfoStart";
import type { LineHost } from "./lineHost";
import { targetText } from "./mapWords";
import { homeOf } from "./racks";

/** 選べる先 1 つ。`map` は、画面の部品の名前 (`data-map`)。 */
export interface LfoOption {
  key: string;
  target: KnobTarget;
  label: string;
  map: string;
  moved: boolean;
}
/** `lfo` が動かせる、同じ持ち主の値のすべて。線の引ける値 (`linear`) だけ。ノートごとの LFO なら、ノートが別々に聞ける値だけ。いまの音源が使わない値は、もう動かしているものだけ。 */
export const targetGroups = (project: Project, track: LineHost, lfo: Lfo) =>
  valuesOf(project, track, (automation) => automation === "linear")
    .map(({ label, options }) => ({
      label,
      options: options.flatMap(({ key, target, label: name, used }): LfoOption[] => {
        const moved = depthOf(lfo, key) !== undefined;
        if (byNote(lfo) && !swaysWithNotes(target)) return [];
        return used || moved ? [{ key, target, label: name, map: targetText(partIn(track.id, target)), moved }] : [];
      }),
    }))
    .filter(({ options }) => options.length > 0);

/** 先 1 つの札。`idle` は、いま動かしても聞こえない理由。 */
export interface Chip {
  key: string;
  target: KnobTarget;
  name: string;
  depth: number;
  idle: string | null;
}
function idleOf(track: LineHost, target: KnobTarget): string | null {
  const stored = storedIn(track, target);
  if (stored !== undefined && scaleOf(target).isOff(stored)) return "つまみがオフなので、動かない";
  const isUnused = (own: Device) =>
    target.type === "device_param" && own.id === target.device && !applies(own, target.param);
  if (track.devices.some(isUnused)) return UNUSED;
  if (target.type !== "device_param") return null;
  const { device: id } = target;
  if (track.devices.some((device) => device.id === id && device.bypassed))
    return "デバイスがバイパス中なので、聞こえない";
  return homeOf(track, id)?.rack.bypassed === true ? "ラックがバイパス中なので、聞こえない" : null;
}
export function chipsOf(project: Project, track: LineHost, lfo: Lfo): readonly Chip[] {
  const groups = targetGroups(project, track, lfo);
  return lfo.targets.map(({ target, depth }) => {
    const key = laneKey(target);
    const group = groups.find(({ options }) => options.some((option) => option.key === key));
    const label = group?.options.find((option) => option.key === key)?.label ?? key;
    const name = target.type === "device_param" ? `${group?.label ?? ""} ${label}` : label;
    return { key, target, name, depth, idle: idleOf(track, target) };
  });
}
