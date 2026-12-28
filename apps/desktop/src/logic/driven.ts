// いま、エンベロープが動かしている値と、手で上書きした値。つまみに出すのは、しまってある値のまま: 動かしているあいだは聞こえないので、
// 印を付けて、なぜかを言う。手で動かすと、その値が鳴り、線に戻すまで (か、次の起動まで) 上書きの印になる。決まりは Rust の `aoto_core::driven_values` と `Playhead::sounding` (driven.test.ts が突き合わせる)。
import type { Playhead, TrackId, View } from "../types";
import { pointingAt } from "./lane";
import { soundsIn } from "./lanePoints";
import type { LaneTarget } from "./laneScale";
import { targetText } from "./mapWords";

/** 部品の名前 (`data-map` と同じ書き方) での、先。 */
export function nameOf(track: TrackId, target: LaneTarget): string {
  const pointed = pointingAt(target);
  return targetText({ ...pointed, track: { id: track } });
}

export const soundingIn = ({ rolling, slots = [] }: Playhead) =>
  rolling ? slots.filter(({ phase }) => phase !== "queued") : [];

/** つまみの値と、鳴っている値の関係: エンベロープが動かしているか、手が上書きしているか。 */
export type Drive = "driven" | "by_hand";

/** エンベロープが動かしている先と、手で上書きした先の、名前のすべて。 */
export function drives(view: Pick<View, "project" | "playhead">): ReadonlyMap<string, Drive> {
  const { overrides = [] } = view.playhead;
  return new Map<string, Drive>([
    ...linesOf(view).map((name) => [name, "driven"] as const),
    ...overrides.map(({ track, target }) => [nameOf(track, target), "by_hand"] as const),
  ]);
}

/** 鳴っているクリップの、何かを動かす線の先。 */
function linesOf({ project, playhead }: Pick<View, "project" | "playhead">): readonly string[] {
  return soundingIn(playhead).flatMap(({ track: id, clip }) => {
    const track = project.tracks.find((one) => one.id === id);
    const playing = track?.clips.find((one) => one?.id === clip);
    if (!playing) return [];
    const { envelopes = [], length_beats: length } = playing;
    return envelopes.filter(({ points }) => soundsIn(points, length)).map(({ target }) => nameOf(id, target));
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
