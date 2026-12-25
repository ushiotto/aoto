import { useCallback, useReducer, useState } from "react";
import { execute } from "../api";
import { createOutbox, type Delivery } from "../logic/outbox";
import { SHOW } from "../logic/request";
import {
  INITIAL_SESSION,
  reportOf,
  sessionReducer,
  type AudioNotice,
  type PanelFace,
  type SessionState,
  type Slot,
} from "../logic/session";
import type { Request, TrackId, View } from "../types";
import { useEditor, useEdits, type Edits } from "./useEdits";
import { useFileActions, type FileActions } from "./useFileActions";
import { useViewSync } from "./useViewSync";

/** 文書についての操作と、文書の外の依頼を送る口。 */
export interface DocumentSession extends SessionState, FileActions, Omit<Edits, "shown"> {
  /** トラックの欄の、その面を開く (null なら閉じる)。 */
  showChain: (track: TrackId | null, face?: PanelFace) => void;
  /** ピアノロールで開くスロットを選ぶ。 */
  select: (at: Slot) => void;
  /** ショートカットの一覧を開く・閉じる。 */
  showShortcuts: (open: boolean) => void;
  /**
   * プロジェクトの外の依頼 (音声の設定) を、ほかの依頼と同じ列で送り、結果を下の帯に出す。前提 (文書と revision) は
   * 付けない。まだ何も表示していなければ、送らない。
   */
  send: (build: (answered: View | null) => Request | null) => Promise<Delivery>;
  /** 音声について起きたこと (アプリからの知らせ、読んだ報告、欄の開け閉め) を、画面の状態に伝える。 */
  notice: (event: AudioNotice) => void;
}

/** `ms` ミリ秒たったら `run` を呼ぶ。戻り値を呼ぶと、やめる。 */
function after(ms: number, run: () => void): () => void {
  const timer = setTimeout(run, ms);
  return () => {
    clearTimeout(timer);
  };
}

/** 画面全体の状態と、文書を動かす操作。音声の操作を足したものが、src/hooks/useSession.ts。 */
export function useDocumentSession(): DocumentSession {
  const [state, emit] = useReducer(sessionReducer, INITIAL_SESSION);
  // 依頼は 1 つずつ順に送り、どれにも「見ていた文書と revision」を添える (src/logic/outbox.ts)。
  const [outbox] = useState(() =>
    createOutbox({
      execute,
      after,
      waiting: (request) => {
        emit({ kind: "waiting", request });
      },
    }),
  );
  // つまみの値の状態は、送るところと一緒に src/logic/editor.ts が持つ。ここにあるのは、画面に出すための写し。
  const { editor, hand } = useEditor(outbox);

  /** アプリのいまの状態を読む。届いた表示は、いま出ているものより新しいときだけ描かれる。 */
  const read = useCallback(async (): Promise<View | null> => {
    const outcome = await execute(SHOW);
    const report = reportOf({ sent: true, request: SHOW, outcome, dropped: 0 });
    if (outcome.ok) editor.heard(outcome.view);
    if (report) emit(report.event);
    return outcome.ok ? outcome.view : null;
  }, [editor]);

  useViewSync({
    load: () => {
      void read();
    },
    onExternal: ({ view, request }) => {
      editor.heard(view);
      emit({ kind: "external", view, request });
    },
    onMoved: (change) => {
      emit({ kind: "moved", change });
    },
    onProtection: (change) => {
      emit({ kind: "protection", change });
    },
  });

  /** 送った依頼の結果を画面に出す。前提が違って断られたら、読み直すだけで、送り直さない。 */
  const show = useCallback(
    (delivery: Delivery) => {
      const report = reportOf(delivery);
      if (!report) return;
      emit(report.event);
      if (!report.reload) return;
      // 見ていた状態が違っていた。続いていたジェスチャーも、そこで終わり。
      editor.endGesture();
      void read();
    },
    [read, editor],
  );

  const { view } = state;

  const { run, grasp, shown } = useEdits({ view, hand, editor, show });

  /**
   * 文書の依頼 (新規・開く・保存・終える、前の起動の作業を取り戻す・捨てる) を、ほかの操作と同じ列で送り、結果を下の帯に出す。前提は、確かめたときに
   * 見ていた表示だけ。
   */
  const sendFile = useCallback(
    async (confirmed: View, request: Request): Promise<Delivery> => {
      // 保存・開く・新規を頼んだら、続いていたジェスチャーは終わり (答えを待たない)。終えないと、保存の直後に同じつまみを
      // 動かしたとき、保存した状態が、まとめた段の途中に埋もれる (Undo で保存した状態に戻れなくなる)。
      // アプリも、保存が通ったらジェスチャーを切る (CLI の保存でも同じ)。
      editor.endGesture();
      const delivery = await outbox.send(confirmed, () => request, true);
      editor.answered(delivery);
      show(delivery);
      return delivery;
    },
    [outbox, editor, show],
  );

  // 新規・開く・保存・窓を閉じる (赤いボタン・⌘W・⌘Q は、どれもここへ来る)。
  const files = useFileActions({
    view,
    outbox,
    after,
    read,
    send: sendFile,
    show: (change) => {
      emit({ kind: "dialog", change });
    },
    failed: (error) => {
      emit({ kind: "failed", line: "aoto --live", error, dropped: 0 });
    },
  });

  const select = useCallback((at: Slot) => {
    emit({ kind: "selected", at });
  }, []);

  const showChain = useCallback((track: TrackId | null, face: PanelFace = "devices") => {
    emit({ kind: "chain", track, face });
  }, []);

  const showShortcuts = useCallback((open: boolean) => {
    emit({ kind: "shortcuts", open });
  }, []);

  const send = useCallback(
    async (build: (answered: View | null) => Request | null): Promise<Delivery> => {
      if (view === null) return { sent: false };
      const delivery = await outbox.aside(build);
      // 文書の外の依頼の答えが運んでくる表示には、ほかの誰かの変更も入っている。
      if (delivery.sent && delivery.outcome.ok) editor.heard(delivery.outcome.view);
      show(delivery);
      return delivery;
    },
    [view, outbox, editor, show],
  );

  return { ...state, view: shown, ...files, run, grasp, showChain, select, showShortcuts, send, notice: emit };
}
