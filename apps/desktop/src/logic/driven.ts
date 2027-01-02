// いま、エンベロープ (クリップのものと、曲の時間の線) が動かしている値と、手で上書きした値。つまみは、鳴っている値 (src/logic/moving.ts) を見せ、
// 印を付けて、なぜかを言う。手で動かすと、その値が鳴り、線に戻すまで (か、次の起動まで) 上書きの印になる。決まりは Rust の `aoto_core::driven_values` と `Playhead::sounding` (driven.test.ts が突き合わせる)。
import { knownClips } from "./clips";
import type {
  ClipId,
  EnvelopeTarget,
  Host,
  LineSummary,
  MacroRef,
  Playhead,
  Project,
  Rack,
  Ref,
  Track,
  TrackId,
  View,
} from "../types";
import { pointAt } from "./host";
import { pointingAt } from "./laneValues";
import type { LaneTarget } from "./laneScale";
import { targetText } from "./mapWords";
import { aimsOf, beatenText, placesOf } from "./macroLines";
import { placedLines, placementAt } from "./placed";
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
    const own = placementAt(song?.list ?? [], beats);
    return own === null ? [] : [own.clip.id];
  });
}

/**
 * つまみの値と、鳴っている値の関係: 自分の線が動かしているか、回しているマクロの線が動かしているか、手が上書きしているか。マクロの位置には、
 * 自分の線があれば `driven` (先がどれも自分の線で動いていても、位置は動く)、その先のすべてを手が上書きしていれば `by_hand`、マクロの線が動かす先の
 * 一部なら `partly`。
 */
export type Drive = "driven" | "by_macro" | "by_hand" | "partly";

/** いま値を動かしている線の並び 1 つ: クリップ 1 つか、曲のもの。鳴る範囲に点のない線は、`sounds` が偽。 */
interface Moving {
  host: HostId;
  racks: readonly Rack[] | undefined;
  lines: readonly { target: LaneTarget; sounds: boolean }[];
}
type Seen = Pick<View, "project" | "playhead">;

/** いま値を動かしている線のすべて。どちらも動かす先は、うしろ (クリップのもの) が勝つ。 */
const movingIn = (view: Seen, heard: readonly ClipId[]): readonly Moving[] => [
  ...songLinesOf(view),
  ...placedLinesOf(view.project, heard),
  ...clipLinesOf(view),
];

/** エンベロープが動かしている先と、手で上書きした先の、名前のすべて。`heard` は、鳴っている配置 ({@link heardAt})。省けば、受け取った位置でのもの。 */
export function drives(view: Seen, heard = heardAt(view, view.playhead.beats)): ReadonlyMap<string, Drive> {
  const { overrides = [] } = view.playhead;
  const all = new Map<string, Drive>();
  const turned = new Map<string, { places: readonly string[]; moved: string[] }>();
  for (const { host, racks, lines } of movingIn(view, heard)) {
    for (const { target, sounds } of lines) {
      if (target.type !== "macro" || !sounds) continue;
      const places = placesOf(racks, target.macro).map((place) => nameOf(host, place));
      const name = nameOf(host, target);
      if (places.length > 0) turned.set(name, { places, moved: turned.get(name)?.moved ?? [] });
    }
    for (const { target, line, macro } of aimsOf(racks, lines)) {
      if (!line.sounds) continue;
      const name = nameOf(host, target);
      all.set(name, macro === null ? "driven" : "by_macro");
      if (macro !== null) turned.get(nameOf(host, { type: "macro", macro }))?.moved.push(name);
    }
  }
  for (const { track, target } of overrides) all.set(nameOf(track, target), "by_hand");
  const held = (name: string) => all.get(name) === "by_hand";
  for (const [macro, { places, moved }] of turned) {
    const part = moved.some((name) => held(name)) ? "partly" : "driven";
    all.set(macro, places.every((name) => held(name)) ? "by_hand" : part);
  }
  return all;
}

/** いま鳴っているマクロの線より、先の自分の線のほうが勝っているマクロの名前と、そのことの文 ({@link beatenText})。 */
export const beatens = (view: Seen, heard: readonly ClipId[]): ReadonlyMap<string, string> =>
  new Map(
    movingIn(view, heard).flatMap(({ host, racks, lines }) =>
      lines.flatMap(({ target }) => {
        const text = target.type === "macro" ? beatenText(racks, lines, target.macro) : null;
        return text === null ? [] : [[nameOf(host, target), text] as const];
      }),
    ),
  );

/** 曲から離れていないトラック。 */
function onTheSong({ tracks }: Project, { sources = [] }: Playhead): readonly Track[] {
  const away = new Set(sources.filter(({ source }) => source !== "song").map(({ track }) => track));
  return tracks.filter(({ id }) => !away.has(id));
}

/** 鳴っている配置 `heard` の線。 */
function placedLinesOf({ tracks }: Project, heard: readonly ClipId[]): readonly Moving[] {
  if (heard.length === 0) return [];
  const own = new Set(heard);
  return tracks.flatMap(({ id, racks, song }) =>
    (song?.list ?? [])
      .filter(({ clip }) => own.has(clip.id))
      .map(({ clip }) => ({ host: id, racks, lines: placedLines(clip) })),
  );
}

/** 曲を鳴らしているトラックと、いつも曲の上にいるマスターの、曲の時間の線。曲が止まっていても、線は値を動かしている (Rust の `Playhead::is_on_the_song`)。 */
function songLinesOf({ project, playhead }: Seen): readonly Moving[] {
  const hosts: readonly { id: HostId; racks?: readonly Rack[]; lines?: readonly LineSummary[] }[] = [
    ...onTheSong(project, playhead),
    { ...project.master, id: "master" },
  ];
  return hosts.map(({ id, racks, lines = [] }) => ({
    host: id,
    racks,
    lines: lines.map(({ target }) => ({ target, sounds: true })),
  }));
}

/** 鳴っているクリップの線。 */
function clipLinesOf({ project, playhead }: Seen): readonly Moving[] {
  return soundingIn(playhead).flatMap(({ track: id, clip }) => {
    const track = project.tracks.find((one) => one.id === id);
    const playing = (track && knownClips(track))?.find((one) => one?.id === clip);
    return track && playing ? [{ host: id, racks: track.racks, lines: playing.envelopes ?? [] }] : [];
  });
}

const NOTES: Readonly<Record<Drive, string>> = {
  driven: "いまはエンベロープが動かしています。手で動かすと、線に戻すまで、その値が鳴ります",
  by_macro: "いまは、回しているマクロの線が動かしています。手で動かすと、線に戻すまで、その値が鳴ります",
  by_hand: "エンベロープを手で上書きしています。線に戻すか、次に起動するまで、この値が鳴ります",
  partly: "マクロの線が動かしている先の一部を、手で上書きしています。線に戻すと、どの先も線のとおりに鳴ります",
};
const CLASSES: Readonly<Record<Drive, string>> = {
  driven: "driven",
  by_macro: "driven",
  by_hand: "by-hand",
  partly: "by-hand",
};

/** 鳴っている値を見せている部品で、しまってある値を言う文。 */
export const storedNote = (stored: string): string => `しまってある値は ${stored}。線がなくなると、この値に戻ります`;

/** 部品の印。どちらでもなければ (`drive` がなければ)、class も文も、もとのまま。`swing` は、LFO が揺らしていれば、そのこと。`beaten` は、マクロの線が負けていれば、そのこと。 */
export function markOf(drive: Drive | undefined, swing?: string, beaten?: string) {
  const notes = [drive && NOTES[drive], beaten, swing].filter((text) => text !== undefined);
  const note = notes.length === 0 ? undefined : notes.join("。");
  return {
    /** 手で、すべてか一部を上書きしているか。 */
    byHand: drive === "by_hand" || drive === "partly",
    /** 値そのものを、手が上書きしているか (先の一部だけではない)。 */
    overridden: drive === "by_hand",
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
