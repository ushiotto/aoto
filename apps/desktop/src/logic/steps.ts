// 選んでもらう手順 (src/logic/conflict.ts、src/logic/recovery.ts) が、待つところで使うもの。
import type { View } from "../types";
import { within, type After } from "./closeWait";
import { READ_WAIT_MS } from "./refusal";

/** 手順の続き。待っているあいだに、閉じた・選び直したら、古い続きは何もしない。 */
export interface Steps {
  /**
   * 続きを 1 つ始める。前の続きは、そこで終わる。`step` は、待つたびに `alive` を見て、false なら何もせずに終わる。
   * 途中で投げられたら (アプリに届かない、など)、まだ続いていれば `failed` に理由を渡す。
   */
  start: (step: (alive: () => boolean) => Promise<void>, failed: (reason: string) => void) => void;
  /** 続きをやめる。 */
  cancel: () => void;
}

export function createSteps(): Steps {
  let turn = 0;
  return {
    start(step, failed) {
      turn += 1;
      const mine = turn;
      const alive = () => turn === mine;
      step(alive).catch((error: unknown) => {
        if (alive()) failed(error instanceof Error ? error.message : String(error));
      });
    },
    cancel() {
      turn += 1;
    },
  };
}

/** 読めなかったときに、ダイアログに出す文。 */
export const UNREADABLE = "アプリのいまの状態を読めませんでした";

/** アプリのいまの状態を読む。時間までに読めなければ null。 */
export async function readNow(deps: { after: After; read: () => Promise<View | null> }): Promise<View | null> {
  const read = await within(deps.after, READ_WAIT_MS, deps.read());
  return read?.value ?? null;
}
