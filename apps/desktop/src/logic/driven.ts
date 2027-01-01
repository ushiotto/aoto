// いま、エンベロープ (クリップのものと、曲の時間の線) が動かしている値と、手で上書きした値。つまみに出すのは、しまってある値のまま: 動かしているあいだは聞こえないので、
// 印を付けて、なぜかを言う。手で動かすと、その値が鳴り、線に戻すまで (か、次の起動まで) 上書きの印になる。決まりは Rust の `aoto_core::driven_values` と `Playhead::sounding` (driven.test.ts が突き合わせる)。
import type {
  ClipId,
  EnvelopeTarget,
  Host,
  LineSummary,
  MacroRef,
  Playhead,
  Project,
  Ref,
  Track,
  TrackId,
  View,
} from "../types";
import { pointAt } from "./host";
import { pointingAt } from "./laneValues";
import type { LaneTarget } from "./laneScale";
import { targetText } from "./mapWords";
import { placementAt, soundingLines } from "./placed";
import type { HostId } from "./slots";

type LineTarget = EnvelopeTarget<Ref<number>, Ref<number>, MacroRef>;

/** 部品の名前 (`data-map` と同じ書き方) での、先。 */
export const nameOf = (host: HostId, target: LaneTarget): string => nameAt(pointAt(host), pointingAt(target));

/** Command の指し方からの {@link nameOf}。マスターの音量だけは、部品の名前が違う。 */
export function nameAt(track: Host<Ref<TrackId>>, target: LineTarget): string {
  if (target.type === "device_param" || target.type === "macro") return targetText({ ...target, track });
  return track === "master" ? "master_volume" : targetText({ ...target, track });
}

export const soundingIn = ({ rolling, slots = [] }: Playhead) =>
  rolling ? slots.filter(({ phase }) => phase !== "queued") : [];

/** 曲を鳴らしているトラックの、拍 `beats` で鳴る配置のクリップ (Rust の `Playhead::sounding`)。曲が動いていなければ、何もない。 */
export function heardAt({ project, playhead }: Pick<View, "project" | "playhead">, beats: number): readonly ClipId[] {
  if (!playhead.rolling) return [];
  return onTheSong(project, playhead).flatMap(({ song }) => {
    const own = placementAt(song?.placements ?? [], beats);
    return own === null ? [] : [own.clip.id];
  });
}

/** つまみの値と、鳴っている値の関係: エンベロープが動かしているか、手が上書きしているか。 */
export type Drive = "driven" | "by_hand";

/** エンベロープが動かしている先と、手で上書きした先の、名前のすべて。`heard` は、鳴っている配置 ({@link heardAt})。省けば、受け取った位置でのもの。 */
export function drives(
  view: Pick<View, "project" | "playhead">,
  heard = heardAt(view, view.playhead.beats),
): ReadonlyMap<string, Drive> {
  const { overrides = [] } = view.playhead;
  return new Map<string, Drive>([
    ...[...clipLinesOf(view), ...placedLinesOf(view.project, heard), ...songLinesOf(view)].map(
      (name) => [name, "driven"] as const,
    ),
    ...overrides.map(({ track, target }) => [nameOf(track, target), "by_hand"] as const),
  ]);
}

/** 曲から離れていないトラック。 */
function onTheSong({ tracks }: Project, { sources = [] }: Playhead): readonly Track[] {
  const away = new Set(sources.filter(({ source }) => source !== "song").map(({ track }) => track));
  return tracks.filter(({ id }) => !away.has(id));
}

/** 鳴っている配置 `heard` の、何かを動かす線の先。 */
function placedLinesOf({ tracks }: Project, heard: readonly ClipId[]): readonly string[] {
  if (heard.length === 0) return [];
  const own = new Set(heard);
  return tracks.flatMap(({ id, song }) =>
    (song?.placements ?? [])
      .filter(({ clip }) => own.has(clip.id))
      .flatMap(({ clip }) => soundingLines(clip).map((target) => nameOf(id, target))),
  );
}

/** 曲を鳴らしているトラックと、いつも曲の上にいるマスターの、曲の時間の線の先。曲が止まっていても、線は値を動かしている (Rust の `Playhead::is_on_the_song`)。 */
function songLinesOf({ project, playhead }: Pick<View, "project" | "playhead">): readonly string[] {
  const hosts: readonly { id: HostId; lines?: readonly LineSummary[] }[] = [
    ...onTheSong(project, playhead),
    { ...project.master, id: "master" },
  ];
  return hosts.flatMap(({ id, lines = [] }) => lines.map(({ target }) => nameOf(id, target)));
}

/** 鳴っているクリップの、何かを動かす線の先。 */
function clipLinesOf({ project, playhead }: Pick<View, "project" | "playhead">): readonly string[] {
  return soundingIn(playhead).flatMap(({ track: id, clip }) => {
    const track = project.tracks.find((one) => one.id === id);
    const playing = track?.clips.find((one) => one?.id === clip);
    if (!playing) return [];
    const { envelopes = [] } = playing;
    return envelopes.filter(({ sounds }) => sounds).map(({ target }) => nameOf(id, target));
  });
}

const NOTES: Readonly<Record<Drive, string>> = {
  driven: "いまはエンベロープが動かしています。手で動かすと、線に戻すまで、その値が鳴ります",
  by_hand: "エンベロープを手で上書きしています。線に戻すか、次に起動するまで、この値が鳴ります",
};
const CLASSES: Readonly<Record<Drive, string>> = { driven: "driven", by_hand: "by-hand" };

/** 部品の印。どちらでもなければ (`drive` がなければ)、class も文も、もとのまま。`swing` は、LFO が揺らしていれば、そのこと。 */
export function markOf(drive: Drive | undefined, swing?: string) {
  const notes = [drive && NOTES[drive], swing].filter((text) => text !== undefined);
  const note = notes.length === 0 ? undefined : notes.join("。");
  return {
    /** 手で上書きしているか。 */
    byHand: drive === "by_hand",
    /** 足す文だけ。なければ undefined。 */
    note,
    /** 文に、わけを足したもの。 */
    say: (text: string) => (note === undefined ? text : `${text}。${note}`),
    classOf: (...names: readonly string[]) =>
      [...names, drive ? CLASSES[drive] : "", swing === undefined ? "" : "swung"]
        .filter((name) => name !== "")
        .join(" ") || undefined,
  };
}
