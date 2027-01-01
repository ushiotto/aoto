// 線で動かせる値: 持ち主 (トラックかマスター) に何があり、いま、いくつか。DOM に依存しない。
import type { Automation, EnvelopeTarget, MixParam, ParamValue, Project } from "../types";
import { applies, KIND_NAMES, paramsOf, valueOf } from "./devices";
import { scaleOf, type KnobTarget, type LaneTarget, type Scale } from "./laneScale";
import type { LineHost } from "./lineHost";
import { captionOf, macrosOf } from "./macros";
import type { ScreenTarget } from "./mapTargets";
import { envelopeText } from "./mapWords";
import { labelsOf } from "./routing";
import type { HostId } from "./slots";

/** ストリップの値の、文と一覧での名前 (つまみの札は、生成された表の `label`)。 */
export const MIX_NAMES: Readonly<Record<MixParam, string>> = { volume_db: "音量", pan: "パン" };

/** 選べる先 1 つ。`key` は、文書の中で 1 つに決まる名前 (CLI の書き方)。 */
export interface LaneOption {
  key: string;
  target: LaneTarget;
  label: string;
  /** いま選んである音源が使う値か (音源の値でなければ、いつも真)。 */
  used: boolean;
  /** もうエンベロープがあるか。 */
  drawn: boolean;
}
/** つまみ 1 つの、{@link LaneOption}。 */
type KnobOption = Omit<LaneOption, "drawn" | "target"> & { target: KnobTarget };
export interface LaneGroup {
  label: string;
  options: readonly LaneOption[];
}

type Id = Readonly<Record<"id", number>>;
/** Command での先の指し方: いつも ID。 */
export function pointingAt(target: KnobTarget): EnvelopeTarget<Id, Id>;
export function pointingAt(target: LaneTarget): EnvelopeTarget<Id, Id, Id>;
export function pointingAt(target: LaneTarget): EnvelopeTarget<Id, Id, Id> {
  switch (target.type) {
    case "device_param":
      return { ...target, device: { id: target.device } };
    case "send_level":
      return { ...target, to: { id: target.to } };
    case "macro":
      return { ...target, macro: { id: target.macro } };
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

const option = (target: KnobTarget, label: string, used = true) => ({ key: laneKey(target), target, label, used });
/** 音源を替えて、使われなくなった値を動かすものが、残っているわけ。 */
export const UNUSED = "いまの音源は使わない値なので、動かない";

/** `track` (マスターでもよい) の値のうち、動かし方 (パラメータの表の `automation`) が `takes` に合うもののすべて。デバイスごと。 */
export function valuesOf(
  { tracks }: Project,
  track: LineHost,
  takes: (automation: Automation) => boolean,
): readonly { label: string; options: readonly KnobOption[] }[] {
  const names = labelsOf(tracks);
  const groups = [
    {
      label: track.name,
      options: [
        option({ type: "track_mix", param: "volume_db" }, MIX_NAMES.volume_db),
        ...(track.strip.pan === undefined ? [] : [option({ type: "track_mix", param: "pan" }, MIX_NAMES.pan)]),
        ...track.sends.map(({ to }) => option({ type: "send_level", to }, `センド ${names.get(to) ?? ""}`)),
      ],
    },
    ...track.devices.map((device, at) => ({
      label: `${at + 1} ${KIND_NAMES[device.kind]}`,
      options: paramsOf(device.kind)
        .filter(({ automation }) => takes(automation))
        .map(({ id, label }) =>
          option({ type: "device_param", device: device.id, param: id }, label, applies(device, id)),
        ),
    })),
  ];
  return groups.filter(({ options }) => options.length > 0);
}

/** ラックごとの、マクロの位置。先のデバイスより前に並べる。 */
const macroGroups = ({ racks = [] }: LineHost, isDrawn: (key: string) => boolean): readonly LaneGroup[] =>
  racks.flatMap((rack, at) => {
    const options = macrosOf(rack).map((macro, index): LaneOption => {
      const target: LaneTarget = { type: "macro", macro: macro.id };
      const key = laneKey(target);
      return { key, target, label: captionOf(macro, index), used: true, drawn: isDrawn(key) };
    });
    return options.length === 0 ? [] : [{ label: `ラック ${at + 1}`, options }];
  });

/**
 * `track` の、線で動かせる先のすべて。`isDrawn` は、その名前の線がもうあるか。いまの音源が使わない値は、線が残っているときだけ、
 * そう書いて並べる (音源を戻せば、また動く)。
 */
export function groupsOf(project: Project, track: LineHost, isDrawn: (key: string) => boolean): readonly LaneGroup[] {
  const [strip, ...devices] = valuesOf(project, track, (automation) => automation !== "never")
    .map(({ label, options }) => ({
      label,
      options: options.flatMap((own) => {
        const drawn = isDrawn(own.key);
        if (!own.used && !drawn) return [];
        return [{ ...own, drawn, label: own.used ? own.label : `${own.label} (${UNUSED})` }];
      }),
    }))
    .filter(({ options }) => options.length > 0);
  return [...(strip ? [strip] : []), ...macroGroups(track, isDrawn), ...devices];
}
/** `track` にしまってある、先 `target` の値。もう無ければ undefined。 */
export function storedIn(track: LineHost, target: LaneTarget): ParamValue | undefined {
  if (target.type === "track_mix") return track.strip[target.param];
  if (target.type === "send_level") return track.sends.find(({ to }) => to === target.to)?.level_db;
  if (target.type === "macro")
    return track.racks?.flatMap((rack) => macrosOf(rack)).find(({ id }) => id === target.macro)?.value;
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
