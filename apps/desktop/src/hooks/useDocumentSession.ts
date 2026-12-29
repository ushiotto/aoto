import { useCallback, useReducer, useState } from "react";
import { reportOf, type Delivery } from "../logic/report";
import { SHOW, type AsideRequest } from "../logic/request";
import {
  INITIAL_SESSION,
  sessionReducer,
  type AudioNotice,
  type BounceNotice,
  type ListNotice,
  type RecordingNotice,
  type PanelFace,
  type SessionState,
  type HostId,
  type Lifted,
  type LineChange,
  type SessionEvent,
  type Chosen,
} from "../logic/session";
import type { JobId, View } from "../types";
import { useEditor } from "./useEditor";
import { useEdits, type Edits, type Roll } from "./useEdits";
import { useFileActions, type FileActions } from "./useFileActions";
import { useSendFile, type SendFile } from "./useSendFile";
import { useViewSync } from "./useViewSync";

/** 画面だけの、選ぶ・持つ・開く。 */
interface Picking {
  /** トラックかマスターの欄の、その面を開く (null なら閉じる)。面を書かなければ、最後に見ていた面。 */
  showChain: (host: HostId | null, face?: PanelFace) => void;
  /** 曲の画面か、セッションの画面を開く。 */
  showSong: (open: boolean) => void;
  /** 曲の画面の下の、線の欄を開け閉めし、見せる線を替える。 */
  showLine: (change: LineChange) => void;
  /** ピアノロールで開くスロットか、曲の配置を選ぶ。null なら、何も選ばない。 */
  select: (at: Chosen | null) => void;
  /** クリップを持つ (⌘X / ⌘C)。null なら、放す。 */
  lift: (lifted: Lifted | null) => void;
}

/** 文書についての操作と、文書の外の依頼を送る口。 */
export interface DocumentSession
  extends SessionState, Picking, FileActions, Omit<Edits, "shown">, Pick<SendFile, "sendFile" | "line" | "after"> {
  roll: Roll;
  /** アプリのいまの状態を読む。 */
  read: () => Promise<View | null>;
  /**
   * プロジェクトの外の依頼 (音声の設定) を、ほかの依頼と同じ列で送り、結果を下の帯に出す。前提 (文書と revision) は
   * 付けない。仕事になったら (テイクの一覧)、終わりまで待つ。まだ何も表示していなければ、送らない。
   * `quiet` なら、通っても断られても、下の帯は前の操作のままにする (画面がひとりでに読むもの。読めなかった理由は、読んだ欄が出す)。
   * 仕事になったら、その名前を `begun` に渡す。
   */
  send: (
    build: (answered: View | null) => AsideRequest | null,
    quiet?: boolean,
    begun?: (job: JobId) => void,
  ) => Promise<Delivery>;
  /** 音声について起きたこと (アプリからの知らせ、読んだ報告、欄の開け閉め) と、一覧の開け閉めを、画面の状態に伝える。 */
  notice: (event: AudioNotice | ListNotice | BounceNotice | RecordingNotice) => void;
  /** 依頼を送らずに終わった操作の理由を、下の帯に出す。 */
  failed: (error: string) => void;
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
  showChain: (host, face) => {
    emit({ kind: "chain", host, ...(face !== undefined && { face }) });
  },
  showSong: (open) => {
    emit({ kind: "song", open });
  },
  showLine: (change) => {
    emit({ kind: "line", change });
  },
});

/** 画面全体の状態と、文書を動かす操作。音声の操作を足したものが、src/hooks/useSession.ts。 */
export function useDocumentSession(): DocumentSession {
  const [state, emit] = useReducer(sessionReducer, INITIAL_SESSION);
  // 依頼は 1 つずつ順に送り、どれにも「見ていた文書と revision」を添える (src/logic/outbox.ts)。
  // つまみの値の状態は、送るところと一緒に src/logic/editor.ts が持つ。ここにあるのは、画面に出すための写し。
  const { execute, after, outbox, editor, hand, arrived, ...parts } = useEditor(emit);

  /** アプリのいまの状態を読む。届いた表示は、いま出ているものより新しいときだけ描かれる。 */
  const read = useCallback(async (): Promise<View | null> => {
    const outcome = await execute(SHOW);
    const report = reportOf({ sent: true, request: SHOW, outcome, dropped: 0 });
    if (outcome.ok) editor.heard(outcome.view);
    if (report) emit(report.event);
    return outcome.ok ? outcome.view : null;
  }, [execute, editor]);

  /** 送った依頼の結果を画面に出す。前提が違って断られたら、読み直すだけで、送り直さない。 */
  const show = useCallback(
    (delivery: Delivery, quiet = false) => {
      const report = reportOf(delivery, quiet);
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

  const { run, grasp, shown, roll } = useEdits(state, parts, { hand, editor, show });

  const { sendFile, line, pressed, settled, jobEnded } = useSendFile({ execute, after, outbox, editor, show });

  useViewSync(state.job ?? state.scan ?? state.exporting, {
    load: start(read),
    onExternal: ({ request, ...change }) => {
      const seen = arrived(change.view);
      editor.heard(seen, request);
      emit({ kind: "external", request, view: seen });
    },
    onMoved: (change) => {
      emit({ kind: "moved", change });
    },
    onProtection: (change) => {
      emit({ kind: "protection", change });
    },
    onJob: ({ job, scan, export: exporting }) => {
      emit({ kind: "job", job: job ?? null, scan: scan ?? null, exporting: exporting ?? null });
    },
    onRecording: (change) => {
      emit({ kind: "recording", change });
    },
    onJobEnd: (end) => {
      const { view: sent, ...rest } = end;
      jobEnded(sent ? { ...rest, view: arrived(sent) } : rest);
    },
    onSamples: (changed) => {
      const seen = arrived(changed);
      editor.heard(seen);
      emit({ kind: "samples", view: seen });
    },
  });

  const failed = useCallback((error: string) => {
    emit({ kind: "failed", line: "aoto --live", error, dropped: 0 });
  }, []);

  // 新規・開く・保存・窓を閉じる (赤いボタン・⌘W・⌘Q は、どれもここへ来る)。
  const files = useFileActions({
    view,
    outbox: pressed,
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
    async (
      build: (answered: View | null) => AsideRequest | null,
      quiet = false,
      begun?: (job: JobId) => void,
    ): Promise<Delivery> => {
      if (view === null) return { sent: false };
      const delivery = await settled(await outbox.aside(build, quiet), begun);
      // 文書の外の依頼の答えが運んでくる表示には、ほかの誰かの変更も入っている。
      if (delivery.sent && delivery.outcome.ok) editor.heard(delivery.outcome.view);
      show(delivery, quiet);
      return delivery;
    },
    [view, outbox, editor, settled, show],
  );

  return {
    ...state,
    view: shown,
    ...files,
    run,
    grasp,
    roll,
    ...picks,
    read,
    sendFile,
    send,
    line,
    after,
    notice: emit,
    failed,
  };
}
