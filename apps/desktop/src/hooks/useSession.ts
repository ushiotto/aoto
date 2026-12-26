import { useCallback } from "react";
import { cancelJobRequest } from "../logic/jobs";
import type { SessionState } from "../logic/session";
import type { JobId } from "../types";
import { useAssets, type AssetActions } from "./useAssets";
import { useAudio, type Audio } from "./useAudio";
import { useDocumentSession, type DocumentSession } from "./useDocumentSession";
import { useKeyboard } from "./useKeyboard";
import { useModal } from "./useModal";
import { useTakes, type TakeActions } from "./useTakes";

export interface Session
  extends
    SessionState,
    Pick<
      DocumentSession,
      "run" | "grasp" | "showChain" | "runFile" | "chooseClose" | "chooseConflict" | "recoveries" | "select" | "lift"
    > {
  /**
   * 音声の設定の操作。音声は文書の外にあるので、知らせを受け取りはじめるのも、状態を読むのも、ここで 1 度だけ
   * (文書が替わって画面の部品が作り直されても、読み直さない)。
   */
  sound: Audio;
  /** 音声ファイルの操作と、その一覧。 */
  assets: AssetActions;
  /** 録音と、録ったテイクの操作。 */
  takes: TakeActions;
  /** ショートカットの一覧を開く・閉じる。 */
  showShortcuts: (open: boolean) => void;
  /** 進んでいる仕事をやめる。書きかけは、アプリが片づける。 */
  cancelJob: (job: JobId) => void;
  /** ダイアログが出ていて、うしろの画面が操作できないか。キーと、画面の `inert` が、同じこの値を見る。 */
  modal: boolean;
}

/** 画面全体の状態と、それを動かす操作: 文書の操作 (src/hooks/useDocumentSession.ts) と、音声の設定の操作。 */
export function useSession(): Session {
  const { send, notice, read, sendFile, failed, ...session } = useDocumentSession();
  const sound = useAudio({ send, notice, preferences: session.preferences, audio: session.audio });
  const showShortcuts = useCallback(
    (open: boolean) => {
      notice({ kind: "shortcuts", open });
    },
    [notice],
  );
  const showAssets = useCallback(
    (open: boolean) => {
      notice({ kind: "assets", open });
    },
    [notice],
  );
  const assets = useAssets({ read, send: sendFile, open: showAssets, failed });
  const last = session.view?.take;
  const latest = last === undefined ? null : `${last.take} ${last.fate.state}`;
  const takes = useTakes({ read, sendFile, send, notice, open: session.takeList, latest });
  const modal = useModal(session);
  // キーの操作は、ボタンと同じ口 (run / runFile) を通る (src/hooks/useKeyboard.ts)。
  useKeyboard({
    view: session.view,
    selected: session.selected,
    lifted: session.lifted,
    modal,
    preferences: session.preferences,
    run: session.run,
    runFile: session.runFile,
    select: session.select,
    lift: session.lift,
    showPreferences: sound.show,
    showShortcuts,
  });
  const cancelJob = useCallback(
    (job: JobId) => {
      void send(() => cancelJobRequest(job));
    },
    [send],
  );
  return { ...session, sound, assets, takes, showShortcuts, modal, cancelJob };
}
