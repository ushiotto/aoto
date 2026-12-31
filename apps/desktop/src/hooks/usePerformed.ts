import { useSyncExternalStore } from "react";
import { clipsSoFar, performedNow, type Performed } from "../logic/performed";
import type { PerformanceChange, PerformedTrack, TrackId, View } from "../types";
import type { Feed } from "./useFeed";

export type PerformedFeed = Feed<Performed, PerformanceChange>;

/** トラック 1 本の、曲に並ぶことになるもの。録っていないか、起動も停止もしていなければ null。このトラックが替わったときだけ、描き直される。 */
export function usePerformedTrack(feed: PerformedFeed, view: View, track: TrackId): PerformedTrack | null {
  return useSyncExternalStore(feed.subscribe, () => performedNow(view, feed.held())?.tracks.get(track) ?? null);
}

/** いま終えたら曲に並ぶ、クリップの数。`counted` は {@link clipsSoFar} のもの。 */
export function useClipsSoFar(feed: PerformedFeed, view: View, counted: boolean): number {
  return useSyncExternalStore(feed.subscribe, () => clipsSoFar(performedNow(view, feed.held()), counted));
}
