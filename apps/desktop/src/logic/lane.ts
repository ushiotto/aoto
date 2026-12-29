// クリップのエンベロープを描く欄 (レーン): 何を動かせるか、いま開いているのは何か。DOM に依存しない。
import { PARAMETERS } from "../parameters";
import type { Automation, Clip, ClipId, ParamValue, Project, Track, TrackId } from "../types";
import { clipIn, contentOf, isNoteClip } from "./clips";
import { KIND_NAMES, valueOf } from "./devices";
import { scaleOf, type LaneTarget, type Scale } from "./laneScale";
import type { Points } from "./lanePoints";
import { envelopeText } from "./mapWords";
import { STEP_BEATS } from "./rollMath";
import { labelsOf } from "./routing";
import type { Sight } from "./window";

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
/** 先の、部品の名前 (`data-map`) としての書き方。 */
export const partIn = (track: TrackId, target: LaneTarget) => ({ ...pointingAt(target), track: { id: track } });
export const partOf = ({ at, target }: Pick<Lane, "at" | "target">) => partIn(at.track, target);
export const laneKey = (target: LaneTarget): string => envelopeText(pointingAt(target));

const envelopeOf = (clip: Clip, key: string) => clip.envelopes?.find(({ target }) => laneKey(target) === key);
/** クリップの、`key` のエンベロープの点。なければ空。 */
export const pointsAt = (clip: Clip | null | undefined, key: string): Points =>
  (clip && envelopeOf(clip, key)?.points) ?? [];

const option = (target: LaneTarget, label: string) => ({ key: laneKey(target), target, label });

/** `track` の値のうち、動かし方 (パラメータの表の `automation`) が `takes` に合うもののすべて。デバイスごと。 */
export function valuesOf(
  { tracks }: Project,
  track: Track,
  takes: (automation: Automation) => boolean,
): readonly { label: string; options: readonly Omit<LaneOption, "drawn">[] }[] {
  const names = labelsOf(tracks);
  const groups = [
    {
      label: track.name,
      options: [
        option({ type: "track_mix", param: "volume_db" }, "音量"),
        option({ type: "track_mix", param: "pan" }, "パン"),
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

/** `track` のクリップのエンベロープで動かせる先のすべて。 */
export const laneGroups = (project: Project, track: Track, clip: Clip): readonly LaneGroup[] =>
  valuesOf(project, track, (automation) => automation !== "never").map(({ label, options }) => ({
    label,
    options: options.map((own) => Object.assign(own, { drawn: envelopeOf(clip, own.key) !== undefined })),
  }));

/** 開いているレーンと、それを替える口。どの先を見せるかは、画面だけの状態。 */
export interface LanePick {
  /** 開いている先の名前 ({@link laneKey})。閉じていれば null。 */
  shown: string | null;
  show: (key: string | null) => void;
}

/** 線のある場所: トラックと、クリップか曲。 */
export interface LaneHome {
  track: TrackId;
  clip: ClipId | "song";
}
/** 同じ場所の、同じ先の線か。`key` はトラックを言わないので、場所と一緒に比べる。 */
export const sameLane = (a: Pick<Lane, "at" | "key">, b: Pick<Lane, "at" | "key">): boolean =>
  a.key === b.key && a.at.clip === b.at.clip && a.at.track === b.at.track;

/** 開いているレーン。 */
export interface Lane {
  at: LaneHome;
  key: string;
  target: LaneTarget;
  /** 何の値か (`4 Filter Cutoff`)。 */
  name: string;
  scale: Scale;
  /** いまの点。エンベロープがなければ空。 */
  points: Points;
  /** つまみの値: エンベロープがないあいだ、鳴っているのはこれ。 */
  stored: ParamValue;
  /** 点を置ける長さ (拍): クリップの長さか、曲の限り。 */
  length: number;
  /** 見えている範囲 (拍)。クリップなら、いつも全体。 */
  sight: Sight;
  /** 点をそろえる格子 (拍)。 */
  step: number;
  /** 波形の上に出ているか (波形の横は音のファイルの中の位置で、線とは並ばない)。 */
  onWave: boolean;
}

/** `track` にしまってある、先 `target` の値。もう無ければ undefined。 */
export function storedIn(track: Track, target: LaneTarget): ParamValue | undefined {
  if (target.type === "track_mix") return track.strip[target.param];
  if (target.type === "send_level") return track.sends.find(({ to }) => to === target.to)?.level_db;
  const device = track.devices.find(({ id }) => id === target.device);
  return device && valueOf(device, target.param);
}

/** `track` の `clip` の、`key` のレーン。先が、そのトラックにない (デバイスを消した、別のトラックを開いた) なら null。 */
export function laneOf(project: Project, track: Track, clip: Clip, key: string | null): Lane | null {
  for (const { label: group, options } of laneGroups(project, track, clip)) {
    const found = options.find((own) => own.key === key);
    const stored = found && storedIn(track, found.target);
    if (found !== undefined && stored !== undefined)
      return {
        at: { track: track.id, clip: clip.id },
        key: found.key,
        target: found.target,
        name: group === track.name ? found.label : `${group} ${found.label}`,
        scale: scaleOf(found.target),
        points: pointsAt(clip, found.key),
        stored,
        length: clip.length_beats,
        sight: { start: 0, end: clip.length_beats },
        step: STEP_BEATS,
        onWave: !isNoteClip(clip),
      };
  }
  return null;
}

/** いまの中身での、同じレーン。クリップか先が、もう無い・クリップの中身を持っていないなら null。 */
export function laneNow(project: Project, { at, key }: Pick<Lane, "at" | "key">): Lane | null {
  if (at.clip === "song") return null;
  const track = clipIn(project, at.clip)?.track;
  const clip = contentOf(project, at.clip);
  return track?.id === at.track && clip ? laneOf(project, track, clip, key) : null;
}

/** 選ぶ欄の、閉じているときの文字。エンベロープがあれば、その数。 */
export const laneTitle = ({ envelopes = [] }: Clip): string =>
  envelopes.length === 0 ? "Env…" : `Env… (${envelopes.length})`;
