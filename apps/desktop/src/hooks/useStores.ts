import { useCallback } from "react";
import type { SessionState } from "../logic/session";
import { useExport, type ExportActions } from "./useExport";
import { useFoundImport, type FoundImports } from "./useFoundImport";
import type { DocumentSession } from "./useDocumentSession";
import { useMakers, type Makers } from "./useMakers";
import { usePresets, type PresetActions } from "./usePresets";
import { useSoundFiles, type SoundFiles } from "./useSoundFiles";
import { useSounds, type SoundActions } from "./useSounds";
import { useTakes, type TakeActions } from "./useTakes";

/** ディスクに置いてあるものの操作と、その一覧。 */
export interface Stores extends Makers {
  /** 音声ファイルの操作と、その一覧。 */
  assets: SoundFiles;
  /** 録音と、録ったテイクの操作。 */
  takes: TakeActions;
  /** 利用者のライブラリのプリセットの操作。 */
  presets: PresetActions;
  /** 音のフォルダと、音を探すこと。 */
  sounds: SoundActions;
  /** 見つけた音を取り込むこと。 */
  imports: FoundImports;
  /** 音を書き出すこと。 */
  exports: ExportActions;
}

type Sent = "read" | "sendFile" | "send" | "line" | "after" | "notice" | "failed";
interface Wiring extends Pick<DocumentSession, Sent> {
  session: Pick<DocumentSession, "select" | "showSong"> &
    Pick<
      SessionState,
      "selected" | "view" | "audio" | "song" | "takeList" | "shelved" | "sounded" | "job" | "asking" | "exporting"
    >;
}

/** 音声ファイル・テイク・プリセット・音のフォルダ。どれも、アプリが別のスレッドで進める仕事になる。 */
export function useStores({ read, sendFile, send, line, after, notice, failed, session }: Wiring): Stores {
  const showAssets = useCallback(
    (open: boolean) => {
      notice({ kind: "assets", open });
    },
    [notice],
  );
  const closeBehind = useCallback(() => {
    notice({ kind: "behind_closed" });
  }, [notice]);
  const assets = useSoundFiles({
    read,
    send,
    sendFile,
    open: showAssets,
    closeBehind,
    failed,
    job: session.job ?? session.asking,
  });
  const last = session.view?.take;
  const latest = last === undefined ? null : `${last.take} ${last.fate.state}`;
  const takes = useTakes({ read, sendFile, send, notice, open: session.takeList, latest });
  const presets = usePresets({
    read,
    sendFile,
    send,
    line,
    after,
    failed,
    shelved: session.shelved,
    document: session.view?.document ?? null,
  });
  const sounds = useSounds({ send, sounded: session.sounded });
  const imports = useFoundImport(assets.importFound, session.view?.document ?? null, session.select);
  const showExport = useCallback(
    (open: boolean) => {
      notice({ kind: "export", open });
    },
    [notice],
  );
  const exports = useExport({
    send,
    open: showExport,
    document: session.view?.document ?? null,
    song: session.song,
    running: session.exporting,
  });
  const makers = useMakers({ read, sendFile, send, failed, notice, session });
  return { assets, takes, presets, sounds, imports, exports, ...makers };
}
