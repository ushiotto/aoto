import { useCallback, useReducer, useState } from "react";
import { execute } from "../api";
import { createOutbox, type Delivery } from "../logic/outbox";
import { SHOW, type AsideRequest } from "../logic/request";
import {
  INITIAL_SESSION,
  reportOf,
  sessionReducer,
  type AudioNotice,
  type ListNotice,
  type PanelFace,
  type SessionState,
  type HostId,
  type Lifted,
  type SessionEvent,
  type Slot,
} from "../logic/session";
import type { View } from "../types";
import { useEditor, useEdits, type Edits } from "./useEdits";
import { useFileActions, type FileActions } from "./useFileActions";
import { useSendFile, type SendFile } from "./useSendFile";
import { useViewSync } from "./useViewSync";

/** 画面だけの、選ぶ・持つ・開く。 */
interface Picking {
  /** トラックかマスターの欄の、その面を開く (null なら閉じる)。 */
  showChain: (host: HostId | null, face?: PanelFace) => void;
  /** ピアノロールで開くスロットを選ぶ。 */
  select: (at: Slot) => void;
  /** クリップを持つ (⌘X / ⌘C)。null なら、放す。 */
  lift: (lifted: Lifted | null) => void;
}

/** 文書についての操作と、文書の外の依頼を送る口。 */
export interface DocumentSession extends SessionState, Picking, FileActions, Omit<Edits, "shown"> {
  /** アプリのいまの状態を読む。 */
  read: () => Promise<View | null>;
  /** 文書の依頼を、ほかの操作と同じ列で送り、仕事になったら終わりまで待って、結果を下の帯に出す。 */
  sendFile: SendFile["sendFile"];
  /**
   * プロジェクトの外の依頼 (音声の設定) を、ほかの依頼と同じ列で送り、結果を下の帯に出す。前提 (文書と revision) は
   * 付けない。まだ何も表示していなければ、送らない。
   */
  send: (build: (answered: View | null) => AsideRequest | null) => Promise<Delivery>;
  /** 音声について起きたこと (アプリからの知らせ、読んだ報告、欄の開け閉め) と、一覧の開け閉めを、画面の状態に伝える。 */
  notice: (event: AudioNotice | ListNotice) => void;
  /** 依頼を送らずに終わった操作の理由を、下の帯に出す。 */
  failed: (error: string) => void;
}

/** `ms` ミリ秒たったら `run` を呼ぶ。戻り値を呼ぶと、やめる。 */
function after(ms: number, run: () => void): () => void {
  const timer = setTimeout(run, ms);
  return () => {
    clearTimeout(timer);
  };
}

/** 新しいものを読む (結果は、読むほうが画面に出す)。 */
const start = (read: () => Promise<unknown>) => () => {
  void read();
};

const picking = (emit: (event: SessionEvent) => void): Picking => ({
  select: (at) => {
    emit({ kind: "selected", at });
  },
  lift: (lifted) => {
    emit({ kind: "lifted", lifted });
  },
  showChain: (host, face = "devices") => {
    emit({ kind: "chain", host, face });
  },
});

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

  const { sendFile, jobEnded } = useSendFile({ execute, after, outbox, editor, show });

  useViewSync(state.job, {
    load: start(read),
    onExternal: (change) => {
      editor.heard(change.view);
      emit({ kind: "external", ...change });
    },
    onMoved: (change) => {
      emit({ kind: "moved", change });
    },
    onProtection: (change) => {
      emit({ kind: "protection", change });
    },
    onJob: ({ job }) => {
      emit({ kind: "job", job: job ?? null });
    },
    onJobEnd: jobEnded,
    onSamples: (changed) => {
      editor.heard(changed);
      emit({ kind: "samples", view: changed });
    },
  });

  const failed = useCallback((error: string) => {
    emit({ kind: "failed", line: "aoto --live", error, dropped: 0 });
  }, []);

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
    failed,
  });

  const [picks] = useState(() => picking(emit));

  const send = useCallback(
    async (build: (answered: View | null) => AsideRequest | null): Promise<Delivery> => {
      if (view === null) return { sent: false };
      const delivery = await outbox.aside(build);
      // 文書の外の依頼の答えが運んでくる表示には、ほかの誰かの変更も入っている。
      if (delivery.sent && delivery.outcome.ok) editor.heard(delivery.outcome.view);
      show(delivery);
      return delivery;
    },
    [view, outbox, editor, show],
  );

  return {
    ...state,
    view: shown,
    ...files,
    run,
    grasp,
    ...picks,
    read,
    sendFile,
    send,
    notice: emit,
    failed,
  };
}
