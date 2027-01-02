import { createContext, useCallback, useContext, useEffect, useEffectEvent, useMemo, useState } from "react";
import { bound } from "../logic/keyBinding";
import { shortcutOf, tooltipOf } from "../logic/keyHelp";
import { OPERATIONS, type OperationId } from "../logic/keymap";
import type { KeyRequest } from "../logic/keyChange";
import type { Delivery } from "../logic/outbox";
import type { Operation } from "../logic/keyPress";
import type { KeyReport } from "../types";
import type { DocumentSession } from "./useDocumentSession";

/** いまのキーの付いた、操作の表。画面のどこでキーを見せるときも、これから読む。 */
export const Keys = createContext<readonly Operation[]>(OPERATIONS);

/** キーの見せ方 (ボタンのツールチップと、文の中のキー)。人が替えれば、替えたキーになる。 */
export function useKeyNames() {
  const operations = useContext(Keys);
  return useMemo(
    () => ({
      tooltipOf: (id: OperationId) => tooltipOf(id, operations),
      shortcutOf: (...ids: readonly OperationId[]) => shortcutOf(ids, operations),
    }),
    [operations],
  );
}

export interface OwnKeys {
  /** アプリの答え。まだ読めていないか、読めなかったら null (既定のキーで動く)。 */
  report: KeyReport | null;
  operations: readonly Operation[];
  /** キーを替える。通ったら、答えのキーが、すぐ効く。 */
  change: (request: KeyRequest) => Promise<Delivery>;
}

interface Wiring extends Pick<DocumentSession, "send"> {
  /** 画面の外 (CLI) が、キーの割り当てを変えた回数。 */
  keyed: number;
  /** はじめの表示が届いたか。 */
  ready: boolean;
  /** ショートカットの一覧が開いているか。 */
  listed: boolean;
}

/** いまのキーを読む。依頼は 1 つずつ進むので、答えは頼んだ順に届く。読めなければ、前のまま。 */
async function readKeys(send: DocumentSession["send"]): Promise<(before: KeyReport | null) => KeyReport | null> {
  const delivery = await send(() => ({ op: "keys" }), true);
  const report = delivery.sent && delivery.outcome.ok ? delivery.outcome.view.keys : undefined;
  return (before) => report ?? before;
}

/** 人が選んだキー。はじめに 1 度読み、画面の外が替えたとき・一覧を開いたときに読み直す。 */
export function useKeys({ send, keyed, ready, listed }: Wiring): OwnKeys {
  const [report, setReport] = useState<KeyReport | null>(null);
  const read = useEffectEvent(() => {
    void readKeys(send).then(setReport);
  });
  // はじめの表示が届くまで、依頼は送られない。届いたら 1 度、そのあとは、画面の外が替えるたびに。
  const turn = ready ? keyed + 1 : 0;
  useEffect(() => {
    if (turn > 0) read();
  }, [turn]);
  // アプリを通さずにファイルを替えた CLI (`--live` なし) からは、知らせが来ない。一覧を開いたら、いまのファイルを見せる。
  useEffect(() => {
    if (listed) read();
  }, [listed]);
  const operations = useMemo(() => bound(OPERATIONS, report), [report]);
  const change = useCallback(
    async (request: KeyRequest) => {
      const delivery = await send(() => request);
      if (delivery.sent && delivery.outcome.ok) setReport(delivery.outcome.view.keys ?? null);
      return delivery;
    },
    [send],
  );
  return { report, operations, change };
}
