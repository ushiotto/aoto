// いま、エンベロープが動かしている値。つまみに出すのは、しまってある値のまま: 手で動かしても、そのクリップが止まるまで聞こえないので、
// 印を付けて、なぜかを言う。決まりは Rust の `aoto_core::driven_values` と `Playhead::sounding` (driven.test.ts が突き合わせる)。
import type { Playhead, TrackId, View } from "../types";
import { pointingAt } from "./lane";
import { soundsIn } from "./lanePoints";
import type { LaneTarget } from "./laneScale";
import { targetText } from "./mapWords";

/** 部品の名前 (`data-map` と同じ書き方) での、先。 */
function nameOf(track: TrackId, target: LaneTarget): string {
  const pointed = pointingAt(target);
  return targetText({ ...pointed, track: { id: track } });
}

const soundingIn = ({ rolling, slots = [] }: Playhead) =>
  rolling ? slots.filter(({ phase }) => phase !== "queued") : [];

/** 動かしている先の名前のすべて。 */
export function drivenNames({ project, playhead }: Pick<View, "project" | "playhead">): ReadonlySet<string> {
  const names = soundingIn(playhead).flatMap(({ track: id, clip }) => {
    const track = project.tracks.find((one) => one.id === id);
    const playing = track?.clips.find((one) => one?.id === clip);
    if (!playing) return [];
    const { envelopes = [], length_beats: length } = playing;
    return envelopes.filter(({ points }) => soundsIn(points, length)).map(({ target }) => nameOf(id, target));
  });
  return new Set(names);
}

const DRIVEN = "いまはエンベロープが動かしています。この値は、クリップが止まると鳴ります";

/** 部品の印。`driven` でなければ、class も文も、もとのまま。 */
export function markOf(driven: boolean) {
  return {
    /** 足す文だけ。なければ undefined。 */
    note: driven ? DRIVEN : undefined,
    /** 文に、わけを足したもの。 */
    say: (text: string) => (driven ? `${text}。${DRIVEN}` : text),
    classOf: (...names: readonly string[]) =>
      [...names, driven ? "driven" : ""].filter((name) => name !== "").join(" ") || undefined,
  };
}
