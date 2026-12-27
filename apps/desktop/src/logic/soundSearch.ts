// 見つけた音の一覧を、1 ページずつ読む手順。何を頼み、何を出すかは soundPages.ts が決める。React にも Tauri にも時計にも依存しない。
//
// 頼むのは、いつも 1 つずつ。続きは、見えているところまでを、はじめから順に読む (続きの印は、前のページにしかない)。
import type { SoundReport } from "../types";
import type { After } from "./closeWait";
import type { Delivery } from "./outbox";
import { whyNot } from "./refusal";
import type { OutsideRequest } from "./request";
import { listOf, nextPage, SHELF, shelfReducer, type ShelfEvent, type SoundAnswer, type SoundList } from "./soundPages";
import { searchRequest } from "./sounds";

/** ほかの仕事が進んでいて探せなかったとき、もう 1 度頼むまでの間隔 (ミリ秒)。 */
export const RETRY_MS = 500;

export interface SearchDeps {
  /** 依頼を送り、仕事が終わるまで待つ。`quiet` なら、下の帯の行は、通っても断られても、前の操作のまま。 */
  send: (request: OutsideRequest, quiet: boolean) => Promise<Delivery>;
  after: After;
  /** 探すと断られる、別の仕事が進んでいるか。 */
  blocked: () => boolean;
  changed: (list: SoundList) => void;
}

export interface SoundSearch {
  /** 欄が出た: 探す。 */
  open: () => void;
  /** 欄が消えた: もう何も頼まない。 */
  close: () => void;
  /** `words` で探す。 */
  ask: (words: string) => void;
  /** 同じ言葉で、はじめから探し直す。終わるまで、前の一覧を残す。 */
  again: () => void;
  /** 上から `rows` 個まで、読んであるようにする。 */
  need: (rows: number) => void;
  /** フォルダが変わった。`report` は、その操作の答え。探し直す。 */
  heard: (report: SoundReport) => void;
  /** 読んでいるページがあれば、その答えを待ってから `run` をする。終わるまで、次は読まない: 探すのと同じ列の仕事が、断られない。 */
  between: <Done>(run: () => Promise<Done>) => Promise<Done>;
}

function answerOf(delivery: Delivery): SoundAnswer {
  if (!delivery.sent) return { kind: "failed", why: whyNot(delivery) };
  const { outcome } = delivery;
  if (outcome.ok) {
    const report = outcome.view.sounds;
    return report?.page === undefined
      ? { kind: "failed", why: "答えに、音の一覧がありません" }
      : { kind: "page", report, page: report.page };
  }
  const { kind } = outcome.refusal;
  if (kind === "job_running") return { kind: "busy" };
  return { kind: kind === "stale" ? kind : "failed", why: whyNot(delivery) };
}

export function createSoundSearch({ send, after, blocked, changed }: SearchDeps): SoundSearch {
  let shelf = SHELF;
  /** ページの切れ目を待っているものと、それが進んでいるか。 */
  const turns: (() => void)[] = [];
  let held = false;
  /** 頼み直す予約をやめる。 */
  let unbook: (() => void) | null = null;

  const put = (event: ShelfEvent) => {
    shelf = shelfReducer(shelf, event);
    if (shelf.halt === "waiting") {
      unbook ??= after(RETRY_MS, () => {
        unbook = null;
        tell({ kind: "resumed" });
      });
    } else {
      unbook?.();
      unbook = null;
    }
    changed(listOf(shelf));
  };
  const tell = (event: ShelfEvent) => {
    put(event);
    void pump();
  };

  const pump = async (): Promise<void> => {
    const asking = held ? null : nextPage(shelf);
    if (asking === null) return;
    if (blocked()) {
      put({ kind: "waited" });
      return;
    }
    put({ kind: "asked", asking });
    const delivery = await send(searchRequest(asking.words, asking.after), asking.quiet);
    put({ kind: "answered", answer: answerOf(delivery) });
    yieldTurn();
  };

  /** 切れ目を待っているものがあれば、それに譲る。なければ、続きを読む。 */
  const yieldTurn = () => {
    const turn = turns.shift();
    held = turn !== undefined;
    if (turn === undefined) void pump();
    else turn();
  };

  return {
    open: () => {
      tell({ kind: "opened" });
    },
    close: () => {
      tell({ kind: "closed" });
    },
    ask: (words) => {
      tell({ kind: "typed", words });
    },
    again: () => {
      tell({ kind: "changed" });
    },
    need: (rows) => {
      tell({ kind: "needed", rows });
    },
    heard: (report) => {
      tell({ kind: "heard", report });
    },
    between: async (run) => {
      if (held || shelf.asking !== null)
        await new Promise<void>((resolve) => {
          turns.push(resolve);
        });
      held = true;
      try {
        return await run();
      } finally {
        yieldTurn();
      }
    },
  };
}
