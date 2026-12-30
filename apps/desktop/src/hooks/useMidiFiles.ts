import { useCallback, useState } from "react";
import type { MidiNews } from "../logic/midiFile";
import type { MidiNotice, SessionState } from "../logic/session";
import type { Slot } from "../logic/slots";
import type { View } from "../types";
import type { DocumentSession } from "./useDocumentSession";
import { useMidiExport, type MidiExportActions } from "./useMidiExport";
import { useMidiImport, type MidiImportActions } from "./useMidiImport";

/** MIDI ファイルの読み書き。 */
export interface MidiFiles {
  reading: MidiImportActions;
  writing: MidiExportActions;
  /** 終わった読み書きの知らせ (その文書のもの)。片づけたら null。 */
  end: { news: MidiNews; document: View["document"] } | null;
  putAway: () => void;
}

interface Wiring extends Pick<DocumentSession, "read" | "sendFile" | "send" | "failed"> {
  notice: (event: MidiNotice | { kind: "export"; open: boolean }) => void;
  session: Pick<SessionState, "view"> & Pick<DocumentSession, "select">;
}

export function useMidiFiles({ notice, session, ...sending }: Wiring): MidiFiles {
  const [end, setEnd] = useState<MidiFiles["end"]>(null);
  const tell = useCallback((news: MidiNews, document: View["document"]) => {
    setEnd({ news, document });
  }, []);
  const place = useCallback(
    (at: Slot | null) => {
      notice({ kind: "midi", at });
    },
    [notice],
  );
  const close = useCallback(() => {
    notice({ kind: "export", open: false });
  }, [notice]);
  const reading = useMidiImport({ ...sending, place, select: session.select, tell });
  const writing = useMidiExport({ send: sending.send, document: session.view?.document ?? null, close, tell });
  const putAway = () => {
    setEnd(null);
  };
  return { reading, writing, end, putAway };
}
