import { useCallback, useEffect, useEffectEvent, useState } from "react";
import { confirmDiscard, onCloseRequested, pickFileToOpen, pickFileToSave } from "../api";
import { createCloser, type Closer, type CloseState } from "../logic/close";

/** ファイルの操作。 */
export interface FileActions {
  /**
   * 新規・開く・保存・窓を閉じる。CLI の `aoto --live new / open / save / quit` と同じ操作。
   * 閉じるときは、送り終えていない操作と、保存していない変更を確かめてから、終える依頼を送る (src/logic/close.ts)。
   */
  runFile: (action: FileAction) => void;
  /** 窓を閉じる手順のダイアログで選んだ。 */
  chooseClose: Closer["choose"];
}
import type { Delivery, Outbox } from "../logic/outbox";
import { fileRequestFor, type FileAction, type SaveConflict } from "../logic/session";
import type { Request, View } from "../types";

/** 画面全体の状態 (src/hooks/useDocumentSession.ts) とのつなぎ。 */
interface Wiring {
  /** 依頼の列 (送り終えていない操作を数え、空になるのを待つ)。 */
  outbox: Pick<Outbox, "pending" | "idle">;
  /** `ms` ミリ秒たったら `run` を呼ぶ。戻り値を呼ぶと、やめる。 */
  after: (ms: number, run: () => void) => () => void;
  /** アプリのいまの状態を読む。 */
  read: () => Promise<View | null>;
  /** 文書の依頼を、ほかの操作と同じ列で送り、結果を下の帯に出す。 */
  send: (seen: View, request: Request) => Promise<Delivery>;
  /** いま下の帯に出ている、保存の競合 (同じ場所へのもう 1 度の保存は、その版を置き換える)。無ければ null。 */
  acknowledged: SaveConflict | null;
  /** いまの段を、画面の状態に伝える。 */
  show: (state: CloseState) => void;
  /** 依頼を作る途中で失敗した (ファイルを選ぶダイアログが開けない、など)。 */
  failed: (error: string) => void;
}

const PROMPTS = { confirmDiscard, pickFileToOpen, pickFileToSave };

/** 保存先を選ぶだけ (閉じる手順は、捨ててよいかを自分のダイアログで尋ねる)。 */
const SAVE_PROMPTS = {
  confirmDiscard: () => Promise.resolve(false),
  pickFileToOpen: () => Promise.resolve(null),
  pickFileToSave,
};

/**
 * ファイルの操作 (新規・開く・保存・窓を閉じる)。どれも、依頼を `send` (ほかの操作と同じ列) で送る。
 *
 * 窓を閉じる手順 (src/logic/close.ts) を持ち、窓を閉じようとした知らせ (赤いボタン、メニューの Close Window・Quit) を
 * 受け取って、手順を始める。アプリは、自分では閉じない: 終える依頼 (`quit`) が通ったときだけ、終わる。
 * ⌘W・⌘Q のキーも、同じ手順へ来る (`runFile("close")`)。
 */
export function useFileActions({ outbox, after, read, send, acknowledged, show, failed }: Wiring): FileActions {
  // 手順は 1 つだけ作る。`read` と `send` は、作り直されない関数であること (useCallback)。
  const [closer] = useState(() =>
    createCloser({
      pending: outbox.pending,
      idle: outbox.idle,
      after,
      read,
      send,
      // 閉じる手順の保存は、「上書きする」とは言わない: ディスクのファイルが変わっていたら、断られて、閉じない
      // (置き換えるのは、Save を押して確かめたときだけ)。
      saveRequest: (seen) => fileRequestFor("save", seen, SAVE_PROMPTS),
      show,
    }),
  );

  const runFile = useCallback(
    (action: FileAction) => {
      if (action === "close") {
        closer.request();
        return;
      }
      const perform = async () => {
        // 確かめる (捨ててよいか、どこに保存するか) 直前の状態を読み、その文書と revision を依頼の前提にする。
        const confirmed = await read();
        if (confirmed === null) return;
        const request = await fileRequestFor(action, confirmed, PROMPTS, acknowledged);
        if (request !== null) await send(confirmed, request);
      };
      perform().catch((error: unknown) => {
        failed(String(error));
      });
    },
    [closer, read, send, failed, acknowledged],
  );

  const onRequested = useEffectEvent(() => {
    closer.request();
  });
  useEffect(() => {
    let unmounted = false;
    let stop = () => {};
    const start = async () => {
      // 購読できなくても、キー (⌘W・⌘Q) からは閉じられる。
      stop = await onCloseRequested(onRequested).catch(() => stop);
      if (unmounted) stop();
    };
    void start();
    return () => {
      unmounted = true;
      stop();
    };
  }, []);
  return { runFile, chooseClose: closer.choose };
}
