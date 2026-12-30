import type { SessionState } from "../logic/session";
import { useBounce, type BounceActions } from "./useBounce";
import type { DocumentSession } from "./useDocumentSession";
import { useMidiFiles, type MidiFiles } from "./useMidiFiles";
import { useSlices, type SliceActions } from "./useSlices";

/** いまの音から、新しいトラックを作ることと、ノートをファイルに出し入れすること。 */
export interface Makers {
  /** トラックをバウンスすること。 */
  bounces: BounceActions;
  /** オーディオクリップを、ドラムのパッドに切り分けること。 */
  slices: SliceActions;
  /** MIDI ファイルの読み書き。 */
  midiFiles: MidiFiles;
}

interface Wiring extends Pick<DocumentSession, "read" | "sendFile" | "send" | "notice" | "failed"> {
  session: Pick<DocumentSession, "select" | "showSong"> &
    Pick<SessionState, "selected" | "view" | "audio" | "song" | "job">;
}

export function useMakers({ read, sendFile, send, notice, failed, session }: Wiring): Makers {
  const bounces = useBounce({ read, sendFile, notice, session });
  const slices = useSlices({ read, sendFile, send, session });
  const midiFiles = useMidiFiles({ read, sendFile, send, failed, notice, session });
  return { bounces, slices, midiFiles };
}
