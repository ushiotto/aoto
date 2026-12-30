// 見つけた音の一覧を、1 ページずつ読む手順。何を頼み、何を出すかは soundPages.ts が決める。React にも Tauri にも依存しない。
//
// 頼むのは、いつも 1 つずつ。続きは、見えているところまでを、はじめから順に読む (続きの印は、前のページにしかない)。
// 答えが要らなくなった依頼 (打ち直した、探し直す) は、名指しでやめて、終わるのを待ってから次を頼む。
import type { JobId, SoundReport } from "../types";
import type { Delivery } from "./outbox";
import { whyNot } from "./refusal";
import type { OutsideRequest } from "./request";
import type { SoundFilter } from "./soundFilter";
import {
  isUnwanted,
  listOf,
  nextPage,
  SHELF,
  shelfReducer,
  type ShelfEvent,
  type SoundAnswer,
  type SoundList,
} from "./soundPages";
import { searchRequest } from "./sounds";

export interface SearchDeps {
  /**
   * 依頼を送り、仕事が終わるまで待つ。`quiet` なら、下の帯の行は、通っても断られても、前の操作のまま。
   * 仕事が始まったら、その名前を `begun` に渡す。
   */
  send: (request: OutsideRequest, quiet: boolean, begun: (job: JobId) => void) => Promise<Delivery>;
  /** 仕事をやめる。もう終わっていても、よい。 */
  cancel: (job: JobId) => void;
  changed: (list: SoundList) => void;
}

export interface SoundSearch {
  /** 欄が出た: 探す。 */
  open: () => void;
  /** 欄が消えた: もう何も頼まない。 */
  close: () => void;
  /** `words` で探す。 */
  ask: (words: string) => void;
  /** `filter` で絞って探す。 */
  narrow: (filter: SoundFilter) => void;
  /** 同じ言葉で、はじめから探し直す。終わるまで、前の一覧を残す。 */
  again: () => void;
  /** 上から `rows` 個まで、読んであるようにする。 */
  need: (rows: number) => void;
  /** フォルダが変わった。`report` は、その操作の答え。探し直す。 */
  heard: (report: SoundReport) => void;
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
  return { kind: kind === "stale" ? kind : "failed", why: whyNot(delivery) };
}

export function createSoundSearch({ send, cancel, changed }: SearchDeps): SoundSearch {
  let shelf = SHELF;
  /** 答えを待っている依頼の仕事。まだ始まっていないか、もうやめたなら null。 */
  let going: JobId | null = null;

  const put = (event: ShelfEvent) => {
    shelf = shelfReducer(shelf, event);
    if (going !== null && isUnwanted(shelf)) {
      cancel(going);
      going = null;
    }
    changed(listOf(shelf));
  };
  const tell = (event: ShelfEvent) => {
    put(event);
    void pump();
  };

  const pump = async (): Promise<void> => {
    const asking = nextPage(shelf);
    if (asking === null) return;
    put({ kind: "asked", asking });
    const delivery = await send(searchRequest(asking.words, asking.filter, asking.after), asking.quiet, (job) => {
      if (isUnwanted(shelf)) cancel(job);
      else going = job;
    });
    going = null;
    tell({ kind: "answered", answer: answerOf(delivery) });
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
    narrow: (filter) => {
      tell({ kind: "filtered", filter });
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
  };
}
