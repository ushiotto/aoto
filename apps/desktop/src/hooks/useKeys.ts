import { createContext, useContext, useEffect, useEffectEvent, useMemo, useState } from "react";
import { bound } from "../logic/keyBinding";
import { shortcutOf, tooltipOf } from "../logic/keyHelp";
import { OPERATIONS, type OperationId } from "../logic/keymap";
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
      shortcutOf: (id: OperationId) => shortcutOf(id, operations),
    }),
    [operations],
  );
}

export interface OwnKeys {
  /** アプリの答え。まだ読めていないか、読めなかったら null (既定のキーで動く)。 */
  report: KeyReport | null;
  operations: readonly Operation[];
}

interface Wiring extends Pick<DocumentSession, "send"> {
  /** 画面の外 (CLI) が、キーの割り当てを変えた回数。 */
  keyed: number;
}

/** いまのキーを読む。依頼は 1 つずつ進むので、答えは頼んだ順に届く。読めなければ、前のまま。 */
async function readKeys(send: DocumentSession["send"]): Promise<(before: KeyReport | null) => KeyReport | null> {
  const delivery = await send(() => ({ op: "keys" }), true);
  const report = delivery.sent && delivery.outcome.ok ? delivery.outcome.view.keys : undefined;
  return (before) => report ?? before;
}

/** 人が選んだキー。はじめに 1 度読み、画面の外が替えたら読み直す。 */
export function useKeys({ send, keyed }: Wiring): OwnKeys {
  const [report, setReport] = useState<KeyReport | null>(null);
  const read = useEffectEvent(() => {
    void readKeys(send).then(setReport);
  });
  useEffect(() => {
    read();
  }, []);
  useEffect(() => {
    if (keyed > 0) read();
  }, [keyed]);
  const operations = useMemo(() => bound(OPERATIONS, report), [report]);
  return { report, operations };
}
