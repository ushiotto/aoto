// 曲の並びが、見ていたままか。DOM に依存しない。
import type { ClipId, Project, Track } from "../types";

const sameId = (a: ClipId, b: ClipId) => a === b || Math.min(a, b) < 0;

/** 同じところに、同じ配置が並んでいるか。答えを待つあいだの仮の番号 (0 より小さい) は、問わない。 */
export function sameSpans(one: Track | undefined, other: Track | undefined): boolean {
  if (one === other) return true;
  const [mine, own] = [one?.song?.placements, other?.song?.placements];
  if (!mine || !own || mine.length !== own.length) return false;
  return mine.every((a, at) => {
    const b = own[at];
    return b !== undefined && a.start === b.start && a.end === b.end && sameId(a.clip.id, b.clip.id);
  });
}

/** どのトラックの曲も同じか。トラックの並びが変わっていれば、違う (行の差で動かすと、別のトラックに着く)。 */
export function sameSongs(one: Pick<Project, "tracks">, other: Pick<Project, "tracks">): boolean {
  if (one.tracks.length !== other.tracks.length) return false;
  return one.tracks.every((track, at) => {
    const own = other.tracks[at];
    if (own?.id !== track.id) return false;
    return (track.song === undefined && own.song === undefined) || sameSpans(track, own);
  });
}

const linesOf = ({ tracks, master }: Pick<Project, "tracks" | "master">): string =>
  JSON.stringify([...tracks, master].map((own) => own.lines ?? []));
/** 曲の時間の線が、どれも同じままか (トラックとマスターの、線ごとの、最後に変わった revision で見る)。 */
export const sameLines = (
  one: Pick<Project, "tracks" | "master">,
  other: Pick<Project, "tracks" | "master">,
): boolean => one === other || linesOf(one) === linesOf(other);
