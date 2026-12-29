// 線で動かせる値: 持ち主 (トラックかマスター) に何があり、いま、いくつか。DOM に依存しない。
import { PARAMETERS } from "../parameters";
import type { Automation, ParamValue, Project } from "../types";
import { KIND_NAMES, valueOf } from "./devices";
import { scaleOf, type LaneTarget, type Scale } from "./laneScale";
import type { LineHost } from "./lineHost";
import type { ScreenTarget } from "./mapTargets";
import { envelopeText } from "./mapWords";
import { labelsOf } from "./routing";
import type { HostId } from "./slots";

/** 選べる先 1 つ。`key` は、文書の中で 1 つに決まる名前 (CLI の書き方)。 */
export interface LaneOption {
  key: string;
  target: LaneTarget;
  label: string;
  /** もうエンベロープがあるか。 */
  drawn: boolean;
}
export interface LaneGroup {
  label: string;
  options: readonly LaneOption[];
}

/** Command での先の指し方: いつも ID。 */
export function pointingAt(target: LaneTarget) {
  switch (target.type) {
    case "device_param":
      return { ...target, device: { id: target.device } };
    case "send_level":
      return { ...target, to: { id: target.to } };
    case "track_mix":
      return target;
    default:
      return target satisfies never;
  }
}
/** 先の、部品の名前 (`data-map`) としての書き方。マスターの線は、音量とデバイスだけ。 */
export function partIn(host: HostId, target: LaneTarget): ScreenTarget {
  const own = pointingAt(target);
  if (host !== "master") return { ...own, track: { id: host } };
  return own.type === "device_param" ? { ...own, track: host } : { type: "master_volume" };
}
export const laneKey = (target: LaneTarget): string => envelopeText(pointingAt(target));

const option = (target: LaneTarget, label: string) => ({ key: laneKey(target), target, label });

/** `track` (マスターでもよい) の値のうち、動かし方 (パラメータの表の `automation`) が `takes` に合うもののすべて。デバイスごと。 */
export function valuesOf(
  { tracks }: Project,
  track: LineHost,
  takes: (automation: Automation) => boolean,
): readonly { label: string; options: readonly Omit<LaneOption, "drawn">[] }[] {
  const names = labelsOf(tracks);
  const groups = [
    {
      label: track.name,
      options: [
        option({ type: "track_mix", param: "volume_db" }, "音量"),
        ...(track.strip.pan === undefined ? [] : [option({ type: "track_mix", param: "pan" }, "パン")]),
        ...track.sends.map(({ to }) => option({ type: "send_level", to }, `センド ${names.get(to) ?? ""}`)),
      ],
    },
    ...track.devices.map((device, at) => ({
      label: `${at + 1} ${KIND_NAMES[device.kind]}`,
      options: PARAMETERS.filter(({ device: kind, automation }) => kind === device.kind && takes(automation)).map(
        ({ id, label }) => option({ type: "device_param", device: device.id, param: id }, label),
      ),
    })),
  ];
  return groups.filter(({ options }) => options.length > 0);
}

/** `track` の、線で動かせる先のすべて。`isDrawn` は、その名前の線がもうあるか。 */
export const groupsOf = (project: Project, track: LineHost, isDrawn: (key: string) => boolean): readonly LaneGroup[] =>
  valuesOf(project, track, (automation) => automation !== "never").map(({ label, options }) => ({
    label,
    options: options.map((own) => Object.assign(own, { drawn: isDrawn(own.key) })),
  }));
/** `track` にしまってある、先 `target` の値。もう無ければ undefined。 */
export function storedIn(track: LineHost, target: LaneTarget): ParamValue | undefined {
  if (target.type === "track_mix") return track.strip[target.param];
  if (target.type === "send_level") return track.sends.find(({ to }) => to === target.to)?.level_db;
  const device = track.devices.find(({ id }) => id === target.device);
  return device && valueOf(device, target.param);
}

/** 先のことだけで決まる、レーンの半分。 */
export interface LaneValue {
  key: string;
  target: LaneTarget;
  /** 何の値か (`4 Filter Cutoff`)。 */
  name: string;
  scale: Scale;
  /** つまみの値: エンベロープがないあいだ、鳴っているのはこれ。 */
  stored: ParamValue;
}
/** `groups` のうち、`key` の先。`track` にない (デバイスを消した、別のトラックを開いた) なら null。 */
export function valueAt(track: LineHost, groups: readonly LaneGroup[], key: string | null): LaneValue | null {
  for (const { label: group, options } of groups) {
    const found = options.find((own) => own.key === key);
    const stored = found && storedIn(track, found.target);
    if (found !== undefined && stored !== undefined)
      return {
        key: found.key,
        target: found.target,
        name: group === track.name ? found.label : `${group} ${found.label}`,
        scale: scaleOf(found.target),
        stored,
      };
  }
  return null;
}
