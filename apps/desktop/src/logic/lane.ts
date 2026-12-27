// クリップのエンベロープを描く欄 (レーン): 何を動かせるか、いま開いているのは何か。DOM に依存しない。
import { PARAMETERS } from "../parameters";
import type { Clip, ParamValue, Project, Track } from "../types";
import { isNoteClip } from "./clips";
import { KIND_NAMES, valueOf } from "./devices";
import { scaleOf, type LaneTarget, type Scale } from "./laneScale";
import type { Points } from "./lanePoints";
import { envelopeText } from "./mapWords";
import type { ClipTarget } from "./rollDrag";
import { labelsOf } from "./routing";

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
/** レーンの先の、部品の名前 (`data-map`) としての書き方。 */
export const partOf = ({ at, target }: Pick<Lane, "at" | "target">) => ({
  ...pointingAt(target),
  track: { id: at.track },
});
export const laneKey = (target: LaneTarget): string => envelopeText(pointingAt(target));

const envelopeOf = (clip: Clip, key: string) => clip.envelopes?.find(({ target }) => laneKey(target) === key);
/** クリップの、`key` のエンベロープの点。なければ空。 */
export const pointsAt = (clip: Clip | null | undefined, key: string): Points =>
  (clip && envelopeOf(clip, key)?.points) ?? [];

/** `track` のクリップのエンベロープで動かせる先のすべて。動かせるかは、パラメータの表が決める (`automation`)。 */
export function laneGroups(project: Project, track: Track, clip: Clip): readonly LaneGroup[] {
  const names = labelsOf(project.tracks);
  const option = (target: LaneTarget, label: string): LaneOption => {
    const key = laneKey(target);
    return { key, target, label, drawn: envelopeOf(clip, key) !== undefined };
  };
  const groups: LaneGroup[] = [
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
      options: PARAMETERS.filter(({ device: kind, automation }) => kind === device.kind && automation !== "never").map(
        ({ id, label }) => option({ type: "device_param", device: device.id, param: id }, label),
      ),
    })),
  ];
  return groups.filter(({ options }) => options.length > 0);
}

/** 開いているレーンと、それを替える口。どの先を見せるかは、画面だけの状態。 */
export interface LanePick {
  /** 開いている先の名前 ({@link laneKey})。閉じていれば null。 */
  shown: string | null;
  show: (key: string | null) => void;
}

/** 開いているレーン。 */
export interface Lane {
  at: ClipTarget;
  key: string;
  target: LaneTarget;
  /** 何の値か (`4 Filter Cutoff`)。 */
  name: string;
  scale: Scale;
  /** いまの点。エンベロープがなければ空。 */
  points: Points;
  /** つまみの値: エンベロープがないあいだ、鳴っているのはこれ。 */
  stored: ParamValue;
  /** クリップの長さ (拍)。 */
  length: number;
  /** 波形の上に出ているか (波形の横は音のファイルの中の位置で、線とは並ばない)。 */
  onWave: boolean;
}

function storedIn(track: Track, target: LaneTarget): ParamValue | undefined {
  if (target.type === "track_mix") return track.strip[target.param];
  if (target.type === "send_level") return track.sends.find(({ to }) => to === target.to)?.level_db;
  const device = track.devices.find(({ id }) => id === target.device);
  return device && valueOf(device, target.param);
}

/** `track` の `clip` の、`key` のレーン。先が、そのトラックにない (デバイスを消した、別のトラックを開いた) なら null。 */
export function laneOf(project: Project, track: Track, clip: Clip, key: string | null): Lane | null {
  for (const { label: group, options } of laneGroups(project, track, clip)) {
    const found = options.find((option) => option.key === key);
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
        onWave: !isNoteClip(clip),
      };
  }
  return null;
}

/** いまの中身での、同じレーン。クリップか先が、もう無ければ null。 */
export function laneNow(project: Project, { at, key }: Pick<Lane, "at" | "key">): Lane | null {
  const track = project.tracks.find(({ id }) => id === at.track);
  const clip = track?.clips.find((one) => one?.id === at.clip);
  return track && clip ? laneOf(project, track, clip, key) : null;
}

/** 選ぶ欄の、閉じているときの文字。エンベロープがあれば、その数。 */
export const laneTitle = ({ envelopes = [] }: Clip): string =>
  envelopes.length === 0 ? "Env…" : `Env… (${envelopes.length})`;
