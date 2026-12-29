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

/** `track` の、線で動かせる先のすべて。`isDrawn` は、その名前の線がもうあるか。 */
export const groupsOf = (project: Project, track: Track, isDrawn: (key: string) => boolean): readonly LaneGroup[] =>
  valuesOf(project, track, (automation) => automation !== "never").map(({ label, options }) => ({
    label,
    options: options.map((own) => Object.assign(own, { drawn: isDrawn(own.key) })),
  }));
/** `track` のクリップのエンベロープで動かせる先のすべて。 */
export const laneGroups = (project: Project, track: Track, clip: Clip): readonly LaneGroup[] =>
  groupsOf(project, track, (key) => envelopeOf(clip, key) !== undefined);

/** 開いているレーンと、それを替える口。どの先を見せるかは、画面だけの状態。 */
export interface LanePick {
  /** 開いている先の名前 ({@link laneKey})。閉じていれば null。 */
  shown: string | null;
  show: (key: string | null) => void;
}

/** 曲の限り (拍。Rust の `aoto_core::MAX_SONG_BEATS`)。 */
const MAX_SONG_BEATS = 1_000_000;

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

/** 先のことだけで決まる、レーンの半分。 */
export type LaneValue = Pick<Lane, "key" | "target" | "name" | "scale" | "stored">;
/** `groups` のうち、`key` の先。`track` にない (デバイスを消した、別のトラックを開いた) なら null。 */
export function valueAt(track: Track, groups: readonly LaneGroup[], key: string | null): LaneValue | null {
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

/** `track` の `clip` の、`key` のレーン。先が、そのトラックになければ null。 */
export function laneOf(project: Project, track: Track, clip: Clip, key: string | null): Lane | null {
  const value = valueAt(track, laneGroups(project, track, clip), key);
  return (
    value && {
      ...value,
      at: { track: track.id, clip: clip.id },
      points: pointsAt(clip, value.key),
      length: clip.length_beats,
      sight: { start: 0, end: clip.length_beats },
      step: STEP_BEATS,
      onWave: !isNoteClip(clip),
    }
  );
}

/**
 * `track` の、曲の時間の `key` のレーン。先が、そのトラックになければ null。線はあるが、その点が画面に無ければ `"unread"`。`sight` は、
 * 見えている範囲と、そこでの格子。
 */
export function songLaneOf(
  project: Project,
  track: Track,
  key: string | null,
  sight: Pick<Lane, "sight" | "step">,
): Lane | "unread" | null {
  const drawn = new Set(track.lines?.map(({ target }) => laneKey(target)));
  const value = valueAt(
    track,
    groupsOf(project, track, (own) => drawn.has(own)),
    key,
  );
  if (value === null) return null;
  const { open_line: open } = project;
  const mine = open?.track === track.id && laneKey(open.line.target) === value.key ? open.line.points : null;
  const points = drawn.has(value.key) ? mine : [];
  if (points === null) return "unread";
  return { ...value, ...sight, at: { track: track.id, clip: "song" }, points, length: MAX_SONG_BEATS, onWave: false };
}

/** いまの中身での、同じレーン。クリップか先が、もう無い・中身を持っていないなら null。 */
export function laneNow(project: Project, lane: Pick<Lane, "at" | "key" | "sight" | "step">): Lane | null {
  const { at, key, sight, step } = lane;
  if (at.clip === "song") {
    const own = project.tracks.find(({ id }) => id === at.track);
    const now = own ? songLaneOf(project, own, key, { sight, step }) : null;
    return now === "unread" ? null : now;
  }
  const track = clipIn(project, at.clip)?.track;
  const clip = contentOf(project, at.clip);
  return track?.id === at.track && clip ? laneOf(project, track, clip, key) : null;
}

/** 選ぶ欄の、閉じているときの文字。エンベロープがあれば、その数。 */
export const laneTitle = ({ envelopes = [] }: Clip): string =>
  envelopes.length === 0 ? "Env…" : `Env… (${envelopes.length})`;
