import type { SessionState } from "../logic/session";
import { useBounce, type BounceActions } from "./useBounce";
import type { DocumentSession } from "./useDocumentSession";
import { useSlices, type SliceActions } from "./useSlices";

/** いまの音から、新しいトラックを作ること。 */
export interface Makers {
  /** トラックをバウンスすること。 */
  bounces: BounceActions;
  /** オーディオクリップを、ドラムのパッドに切り分けること。 */
  slices: SliceActions;
}

interface Wiring extends Pick<DocumentSession, "read" | "sendFile" | "send" | "notice"> {
  session: Pick<DocumentSession, "select" | "showSong"> &
    Pick<SessionState, "selected" | "view" | "audio" | "song" | "job">;
}

export function useMakers({ read, sendFile, send, notice, session }: Wiring): Makers {
  const bounces = useBounce({ read, sendFile, notice, session });
  const slices = useSlices({ read, sendFile, send, session });
  return { bounces, slices };
}
