// クリップのエンベロープを描く欄 (レーン): 何を動かせるか、いま開いているのは何か。DOM に依存しない。
import { SONG_LIMIT } from "../parameters";
import type { Clip, ClipId, Project, Track } from "../types";
import { clipIn, contentOf, isNoteClip } from "./clips";
import type { Grid, Points } from "./lanePoints";
import { groupsOf, laneKey, partIn, valueAt, type LaneGroup, type LaneValue } from "./laneValues";
import { findLineHost, type LineHost } from "./lineHost";
import { rivalText } from "./macroLines";
import { STEP_BEATS } from "./rollMath";
import type { HostId } from "./slots";
import type { Sight } from "./window";

export const partOf = ({ at, target }: Pick<Lane, "at" | "target">) => partIn(at.track, target);

const envelopeOf = (clip: Clip, key: string) => clip.envelopes?.find(({ target }) => laneKey(target) === key);
/** クリップの、`key` のエンベロープの点。なければ空。 */
export const pointsAt = (clip: Clip | null | undefined, key: string): Points =>
  (clip && envelopeOf(clip, key)?.points) ?? [];

/** `track` のクリップのエンベロープで動かせる先のすべて。 */
export const laneGroups = (project: Project, track: Track, clip: Clip): readonly LaneGroup[] =>
  groupsOf(project, track, (key) => envelopeOf(clip, key) !== undefined);

/** 開いているレーンと、それを替える口。どの先を見せるかは、画面だけの状態。 */
export interface LanePick {
  /** 開いている先の名前 ({@link laneKey})。閉じていれば null。 */
  shown: string | null;
  show: (key: string | null) => void;
}

/** 線のある場所: 持ち主と、クリップか曲。マスターにあるのは、曲の線だけ。 */
export interface LaneHome {
  track: HostId;
  clip: ClipId | "song";
}
/** 同じ場所の、同じ先の線か。`key` はトラックを言わないので、場所と一緒に比べる。 */
export const sameLane = (a: Pick<Lane, "at" | "key">, b: Pick<Lane, "at" | "key">): boolean =>
  a.key === b.key && a.at.clip === b.at.clip && a.at.track === b.at.track;

/** 開いているレーン。 */
export interface Lane extends LaneValue {
  at: LaneHome;
  /** いまの点。エンベロープがなければ空。 */
  points: Points;
  /** 点を置ける長さ (拍): クリップの長さか、曲の限り。 */
  length: number;
  /** 見えている範囲 (拍)。クリップなら、いつも全体。 */
  sight: Sight;
  /** 点をそろえる格子。 */
  step: Grid;
  /** 波形の上に出ているか (波形の横は音のファイルの中の位置で、線とは並ばない)。 */
  onWave: boolean;
  /** マクロとその先の、どちらの線が勝つか ({@link rivalText})。言うことがなければ null。 */
  rival: string | null;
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
      rival: rivalText(track.racks, clip.envelopes ?? [], value.target),
    }
  );
}

/**
 * `track` の、曲の時間の `key` のレーン。先が、そのトラックになければ null。線はあるが、その点が画面に無ければ `"unread"`。`sight` は、
 * 見えている範囲と、そこでの格子。
 */
export function songLaneOf(
  project: Project,
  track: LineHost,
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
  const rival = rivalText(track.racks, track.lines ?? [], value.target);
  return {
    ...value,
    ...sight,
    at: { track: track.id, clip: "song" },
    points,
    length: SONG_LIMIT,
    onWave: false,
    rival,
  };
}

/** いまの中身での、同じレーン。クリップか先が、もう無い・中身を持っていないなら null。 */
export function laneNow(project: Project, lane: Pick<Lane, "at" | "key" | "sight" | "step">): Lane | null {
  const { at, key, sight, step } = lane;
  if (at.clip === "song") {
    const own = findLineHost(project, at.track);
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
