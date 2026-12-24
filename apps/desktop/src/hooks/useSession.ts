import { useCallback, useReducer, useRef, useState } from "react";
import { confirmDiscard, execute, pickFileToOpen, pickFileToSave } from "../api";
import { nextGesture, type Gesture } from "../logic/gesture";
import { createOutbox, type Delivery } from "../logic/outbox";
import { believedOf, dispatchRequest, SHOW } from "../logic/request";
import {
  fileRequestFor,
  fileShortcut,
  INITIAL_SESSION,
  reportOf,
  sessionReducer,
  type FileAction,
  type SessionState,
  type Slot,
} from "../logic/session";
import type { Command, View } from "../types";
import { useViewSync } from "./useViewSync";
import { useWindowKeydown } from "./useWindowKeydown";

export interface Session extends SessionState {
  /** プロジェクトを変える唯一の経路。CLI の `aoto --live <コマンド>` と同じ操作。 */
  run: (command: Command) => void;
  /** 新規・開く・保存。CLI の `aoto --live new / open / save` と同じ操作。 */
  runFile: (action: FileAction) => void;
  /** ピアノロールで開くスロットを選ぶ。 */
  select: (at: Slot) => void;
}

const PROMPTS = { confirmDiscard, pickFileToOpen, pickFileToSave };

/** 画面全体の状態と、それを動かす操作。 */
export function useSession(): Session {
  const [state, emit] = useReducer(sessionReducer, INITIAL_SESSION);
  // 依頼は 1 つずつ順に送り、どれにも「見ていた文書と revision」を添える (src/logic/outbox.ts)。
  const [outbox] = useState(() => createOutbox(execute));
  // 続いているジェスチャー (つまみを続けて動かしているあいだ)。画面には出さないので、state にはしない。
  const gesture = useRef<Gesture | null>(null);

  /** アプリのいまの状態を読む。届いた表示は、いま出ているものより新しいときだけ描かれる。 */
  const read = useCallback(async (): Promise<View | null> => {
    const outcome = await execute(SHOW);
    const report = reportOf({ sent: true, request: SHOW, outcome });
    if (report) emit(report.event);
    return outcome.ok ? outcome.view : null;
  }, []);

  useViewSync({
    load: () => {
      void read();
    },
    onExternal: ({ view, request }) => {
      emit({ kind: "external", view, request });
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
      gesture.current = null;
      void read();
    },
    [read],
  );

  const { view } = state;

  const run = useCallback(
    (command: Command) => {
      if (view === null) return;
      const seen = believedOf(view);
      gesture.current = nextGesture(gesture.current, command, seen, Date.now());
      const key = gesture.current?.key;
      void outbox.send(seen, (believed) => dispatchRequest(command, believed, key)).then(show);
    },
    [view, outbox, show],
  );

  const runFile = useCallback(
    (action: FileAction) => {
      const perform = async () => {
        // 確かめる (捨ててよいか、どこに保存するか) 直前の状態を読み、その文書と revision を依頼の前提にする。
        const confirmed = await read();
        if (confirmed === null) return;
        const request = await fileRequestFor(action, confirmed, PROMPTS);
        if (request === null) return;
        const delivery = await outbox.send(believedOf(confirmed), () => request, false);
        // 保存・開く・新規が成功したら、続いていたジェスチャーを切る。切らないと、保存の直後に同じつまみを動かしたとき、
        // 保存した状態が、まとめた段の途中に埋もれる (Undo で保存した状態に戻れなくなる)。
        if (delivery.sent && delivery.outcome.ok) gesture.current = null;
        show(delivery);
      };
      perform().catch((error: unknown) => {
        emit({ kind: "failed", line: "aoto --live", error: String(error) });
      });
    },
    [read, outbox, show],
  );

  useWindowKeydown((event) => {
    const action = fileShortcut(event);
    if (action === null) return;
    event.preventDefault();
    runFile(action);
  });

  const select = useCallback((at: Slot) => {
    emit({ kind: "selected", at });
  }, []);

  return { ...state, run, runFile, select };
}
