import { useCallback, useReducer } from "react";
import { confirmDiscard, dispatch, file, getView, pickFileToOpen, pickFileToSave } from "../api";
import { requestToCli, toCli } from "../logic/cli";
import {
  fileRequestFor,
  fileShortcut,
  INITIAL_SESSION,
  sessionReducer,
  type ClipAt,
  type FileAction,
  type SessionState,
} from "../logic/session";
import type { Command } from "../types";
import { useViewSync } from "./useViewSync";
import { useWindowKeydown } from "./useWindowKeydown";

export interface Session extends SessionState {
  /** プロジェクトを変える唯一の経路。CLI の `aoto --live <コマンド>` と同じ操作。 */
  run: (command: Command) => void;
  /** 新規・開く・保存。CLI の `aoto --live new / open / save` と同じ操作。 */
  runFile: (action: FileAction) => void;
  /** ピアノロールで開くクリップを選ぶ。 */
  select: (at: ClipAt) => void;
}

const PROMPTS = { confirmDiscard, pickFileToOpen, pickFileToSave };

/** 画面全体の状態と、それを動かす操作。 */
export function useSession(): Session {
  const [state, emit] = useReducer(sessionReducer, INITIAL_SESSION);

  useViewSync({
    onLoaded: (view) => {
      emit({ kind: "loaded", view });
    },
    onLoadFailed: (error) => {
      emit({ kind: "failed", line: requestToCli({ op: "show" }), error: String(error) });
    },
    onExternal: ({ view, request }) => {
      emit({ kind: "external", view, request });
    },
  });

  const run = useCallback((command: Command) => {
    const line = toCli(command);
    const perform = async () => {
      emit({ kind: "ran", line, command, view: await dispatch(command) });
    };
    perform().catch((error: unknown) => {
      emit({ kind: "failed", line, error: String(error) });
    });
  }, []);

  const runFile = useCallback((action: FileAction) => {
    let line = "aoto --live";
    const perform = async () => {
      const request = await fileRequestFor(action, await getView(), PROMPTS);
      if (request === null) return;
      line = requestToCli(request);
      emit({ kind: "file_done", view: await file(request), request });
    };
    perform().catch((error: unknown) => {
      emit({ kind: "failed", line, error: String(error) });
    });
  }, []);

  useWindowKeydown((event) => {
    const action = fileShortcut(event);
    if (action === null) return;
    event.preventDefault();
    runFile(action);
  });

  const select = useCallback((at: ClipAt) => {
    emit({ kind: "selected", at });
  }, []);

  return { ...state, run, runFile, select };
}
