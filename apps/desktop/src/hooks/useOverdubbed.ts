import { useSyncExternalStore } from "react";
import { overdubbedIn, type Overdubbed, type OverdubbedNote } from "../logic/overdubbed";
import type { ClipId, OverdubChange, View } from "../types";
import type { Feed } from "./useFeed";

export type OverdubFeed = Feed<Overdubbed, OverdubChange>;

/** クリップ `clip` に重ねて録っていて、弾き終えたノート。増えたときだけ、描き直される。 */
export function useOverdubbed(feed: OverdubFeed, view: View, clip: ClipId): readonly OverdubbedNote[] {
  return useSyncExternalStore(feed.subscribe, () => overdubbedIn(view, feed.held(), clip));
}
