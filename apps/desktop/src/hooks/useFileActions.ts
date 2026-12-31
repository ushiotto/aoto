import { useCallback, useEffect, useEffectEvent, useState } from "react";
import { confirmDiscard, onCloseRequested, pickFileToOpen, pickFileToSave } from "../api";
import { createCloser, type CloseDeps, type Closer } from "../logic/close";
import { createConflicts, type Conflicts } from "../logic/conflict";

/** ファイルの操作。 */
export interface FileActions {
  /**
   * 新規・開く・保存・窓を閉じる。CLI の `aoto --live new / open / save / quit` と同じ操作。
   * 閉じるときは、送り終えていない操作と、保存していない変更を確かめてから、終える依頼を送る (src/logic/close.ts)。
   */
  runFile: (action: FileAction) => void;
  /** 窓を閉じる手順のダイアログで選んだ。 */
  chooseClose: Closer["choose"];
  /** 保存の競合のダイアログで選んだ。 */
  chooseConflict: Conflicts["choose"];
  /** 前の起動が残した、保存していない作業のダイアログの操作。 */
  recoveries: Pick<Recoveries, "open" | "pick" | "choose">;
}
import type { Dialogs } from "../logic/dialogs";
import type { Recoveries } from "../logic/recovery";
import { fileOrder, fileRequestFor, type FileAction } from "../logic/fileRequests";
import { layFirst } from "../logic/layFirst";
import type { View } from "../types";
import { useRecovery } from "./useRecovery";

/** 演奏を終える依頼の送り口。 */
type Laying = Parameters<typeof layFirst>[1];

/** 画面全体の状態 (src/hooks/useDocumentSession.ts) とのつなぎ。 */
interface Wiring {
  /** いま描かれている表示。まだ無ければ null。 */
  view: View | null;
  /** 依頼の列 (送り終えていない操作を数え、空になるのを待つ)。 */
  outbox: Pick<CloseDeps, "pending" | "idle">;
  /** `ms` ミリ秒たったら `run` を呼ぶ。戻り値を呼ぶと、やめる。 */
  after: (ms: number, run: () => void) => () => void;
  /** アプリのいまの状態を読む。 */
  read: () => Promise<View | null>;
  /** 文書の依頼を、ほかの操作と同じ列で送り、結果を下の帯に出す。 */
  send: CloseDeps["send"];
  /** 演奏を終える依頼を、同じ列で送る。作り直されない関数であること。 */
  aside: (build: () => Parameters<Laying>[0]) => ReturnType<Laying>;
  /** いまの段を、画面の状態に伝える。 */
  show: (change: Partial<Dialogs>) => void;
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
 *
 * 保存が競合として断られたら、どうするかを選んでもらう手順 (src/logic/conflict.ts) に渡す。閉じる途中の保存も同じ。
 */
export function useFileActions(wiring: Wiring): FileActions {
  const { view, outbox, after, read, send, aside, show, failed } = wiring;
  /** 文書を離れる前に、録っている演奏を曲に並べ、弾いたノートをクリップに置く。 */
  const lay = useCallback((seen: View) => layFirst(seen, (request) => aside(() => request), read), [aside, read]);
  // 手順は 1 つずつだけ作る。`read` と `send` は、作り直されない関数であること (useCallback)。
  const [conflicts] = useState(() =>
    createConflicts({
      after,
      read,
      send,
      pick: pickFileToSave,
      show: (conflict) => {
        show({ conflict });
      },
    }),
  );
  useEffect(() => {
    if (view !== null) conflicts.see(view);
  }, [conflicts, view]);
  // 起動したとき・作業の残っているファイルを開いたとき、取り戻すかを尋ねる。
  const recoveries = useRecovery(view, {
    after,
    read,
    send,
    show: (recovery) => {
      show({ recovery });
    },
  });
  const [closer] = useState(() =>
    createCloser({
      pending: outbox.pending,
      idle: outbox.idle,
      after,
      read,
      send,
      lay,
      saveRequest: (seen) => fileRequestFor("save", seen, SAVE_PROMPTS),
      resolve: conflicts.resolve,
      takeOver() {
        conflicts.dismiss();
        recoveries.dismiss();
      },
      show: (closing) => {
        show({ closing });
      },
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
        // 読み直した文書が、押したときに見ていたものとは限らない。尋ねる前に確かめる。
        const order = await fileOrder(action, view ?? confirmed, confirmed, { ...PROMPTS, lay });
        if ("why" in order) failed(order.why);
        else if (order.request !== null) await conflicts.resolve(order.base, await send(order.base, order.request));
      };
      perform().catch((error: unknown) => {
        failed(String(error));
      });
    },
    [view, closer, conflicts, read, send, lay, failed],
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
  return { runFile, chooseClose: closer.choose, chooseConflict: conflicts.choose, recoveries };
}
