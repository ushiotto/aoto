import { useCallback } from "react";
import { cancelJobRequest } from "../logic/jobs";
import type { JobId } from "../types";
import type { DocumentSession } from "./useDocumentSession";
import { useWide } from "./useWide";

/** 画面に重ねる欄の開け閉めと、待っている仕事をやめること。 */
export interface Panes {
  /** ショートカットの一覧を開く・閉じる。 */
  showShortcuts: (open: boolean) => void;
  /** 音を探す欄を開く・閉じる。 */
  showBrowser: (open: boolean) => void;
  /** 進んでいる仕事をやめる。書きかけは、アプリが片づける。 */
  cancelJob: (job: JobId) => void;
}

export function usePanes({ send, notice }: Pick<DocumentSession, "send" | "notice">): Panes {
  useWide(notice);
  const showShortcuts = useCallback(
    (open: boolean) => {
      notice({ kind: "shortcuts", open });
    },
    [notice],
  );
  const showBrowser = useCallback(
    (open: boolean) => {
      notice({ kind: "browser", open });
    },
    [notice],
  );
  const cancelJob = useCallback(
    (job: JobId) => {
      void send(() => cancelJobRequest(job));
    },
    [send],
  );
  return { showShortcuts, showBrowser, cancelJob };
}
