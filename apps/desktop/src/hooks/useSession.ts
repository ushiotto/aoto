import { useCallback, useReducer, useRef } from "react";
import { confirmDiscard, dispatch, file, getView, pickFileToOpen, pickFileToSave } from "../api";
import { requestToCli, toCli } from "../logic/cli";
import { nextGesture, type Gesture } from "../logic/gesture";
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

  // 続いているジェスチャー (つまみを続けて動かしているあいだ)。画面には出さないので、state にはしない。
  const gesture = useRef<Gesture | null>(null);
  const revision = state.view?.revision ?? 0;

  const run = useCallback(
    (command: Command) => {
      gesture.current = nextGesture(gesture.current, command, revision, Date.now());
      const key = gesture.current?.key;
      const line = toCli(command, undefined, key);
      const perform = async () => {
        const view = await (key === undefined ? dispatch(command) : dispatch(command, key));
        emit({ kind: "ran", line, command, view });
      };
      perform().catch((error: unknown) => {
        emit({ kind: "failed", line, error: String(error) });
      });
    },
    [revision],
  );

  const runFile = useCallback((action: FileAction) => {
    let line = "aoto --live";
    const perform = async () => {
      const request = await fileRequestFor(action, await getView(), PROMPTS);
      if (request === null) return;
      line = requestToCli(request);
      const view = await file(request);
      // 保存・開く・新規が成功したら、続いていたジェスチャーを切る。切らないと、保存の直後に同じつまみを動かしたとき、
      // 保存した状態が、まとめた段の途中に埋もれる (Undo で保存した状態に戻れなくなる)。
      gesture.current = null;
      emit({ kind: "file_done", view, request });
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
