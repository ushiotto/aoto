// 見つけた音の一覧を、1 ページずつ読む。React にも Tauri にも時計にも依存しない。
//
// - 頼むのは、いつも 1 つずつ。答えを待つあいだに言葉が変わったら、その答えは使わず、いちばん新しい言葉で探し直す。
// - 続きは、見えているところまでを、はじめから順に読む (続きの印は、前のページにしかない)。見えるところが戻ったら、そこで止まる。
// - 続きを頼んだら索引が変わっていた (`stale`) ときは、はじめから読み直す。1 つの一覧に、2 つの索引の音を混ぜない。
import type { SoundCursor, SoundEntry, SoundReport } from "../types";
import type { After } from "./closeWait";
import type { Delivery } from "./outbox";
import { whyNot } from "./refusal";
import type { OutsideRequest } from "./request";
import { searchRequest } from "./sounds";

/** ほかの仕事が進んでいて探せなかったとき、もう 1 度頼むまでの間隔 (ミリ秒)。 */
export const RETRY_MS = 500;

/** 画面に出す一覧。 */
export interface SoundList {
  /** 見るフォルダと、索引の状態。まだ読めていなければ null。 */
  report: SoundReport | null;
  /** `sounds` を探した言葉。 */
  words: string;
  /** 読んだところまで。はじめから、すき間なく並ぶ。 */
  sounds: readonly SoundEntry[];
  /** 読んでいないものも合わせた数。 */
  matched: number;
  /** ほかの仕事が終わるのを待っている。 */
  waiting: boolean;
  /** 探せなかった理由。頼み直すまで、続きは読まない。 */
  unread: string | null;
}

export const NO_SOUNDS: SoundList = { report: null, words: "", sounds: [], matched: 0, waiting: false, unread: null };

export interface SearchDeps {
  /** 依頼を送り、仕事が終わるまで待つ。`quiet` なら、下の帯の行は、前の操作のまま。 */
  send: (request: OutsideRequest, quiet: boolean) => Promise<Delivery>;
  after: After;
  /** 探すと断られる、別の仕事が進んでいるか。 */
  blocked: () => boolean;
  changed: (list: SoundList) => void;
}

export interface SoundSearch {
  /** `words` で探す。 */
  ask: (words: string) => void;
  /** 同じ言葉で、はじめから探し直す。終わるまで、前の一覧を残す。 */
  again: () => void;
  /** 上から `rows` 個まで、読んであるようにする。 */
  need: (rows: number) => void;
  /** フォルダの操作の答えにある、フォルダと索引の状態。 */
  heard: (report: SoundReport) => void;
  /** 読んでいるページがあれば、その答えを待ってから `run` をする。終わるまで、次は読まない: 探すのと同じ列の仕事が、断られない。 */
  between: <Done>(run: () => Promise<Done>) => Promise<Done>;
}

export function createSoundSearch({ send, after, blocked, changed }: SearchDeps): SoundSearch {
  let list = NO_SOUNDS;
  let next: SoundCursor | undefined;
  let wanted = { words: "", quiet: true };
  /** はじめから探すことになっているか。 */
  let fresh = false;
  let needed = 0;
  let asking = false;
  /** ページの切れ目を待っているもの。 */
  const turns: (() => void)[] = [];

  const show = (change: Partial<SoundList>) => {
    list = { ...list, ...change };
    changed(list);
  };

  const wait = () => {
    show({ waiting: true });
    after(RETRY_MS, () => {
      list = { ...list, waiting: false };
      void pump();
    });
  };

  /** ページ 1 つの答えを採る。`first` は、はじめのページか。 */
  const take = (delivery: Delivery, first: boolean, words: string) => {
    if (delivery.sent && delivery.outcome.ok) {
      const { sounds: report } = delivery.outcome.view;
      // 待つあいだに、別のことを頼まれた。
      if (fresh || report?.page === undefined) return;
      const { sounds, matched, next: more } = report.page;
      next = more;
      show({ report, words, matched, unread: null, sounds: first ? sounds : [...list.sounds, ...sounds] });
      return;
    }
    const kind = delivery.sent && !delivery.outcome.ok ? delivery.outcome.refusal.kind : null;
    if (kind === "job_running") {
      fresh ||= first;
      wait();
    } else if (kind === "stale" && !first) {
      wanted = { words: list.words, quiet: true };
      fresh = true;
    } else if (!fresh) {
      next = undefined;
      show({ unread: whyNot(delivery) });
    }
  };

  const pump = async (): Promise<void> => {
    if (asking || list.waiting) return;
    const first = fresh;
    if (!first && (next === undefined || list.sounds.length >= needed)) return;
    if (blocked()) {
      wait();
      return;
    }
    const { words, quiet } = first ? wanted : { words: list.words, quiet: true };
    asking = true;
    fresh = false;
    const delivery = await send(searchRequest(words, first ? undefined : next), quiet);
    take(delivery, first, words);
    yieldTurn();
  };

  /** 切れ目を待っているものがあれば、それに譲る。なければ、続きを読む。 */
  const yieldTurn = () => {
    const turn = turns.shift();
    asking = turn !== undefined;
    if (turn === undefined) void pump();
    else turn();
  };

  const ask = (words: string, quiet: boolean) => {
    wanted = { words, quiet };
    fresh = true;
    void pump();
  };
  return {
    ask: (words) => {
      ask(words, false);
    },
    again: () => {
      ask(wanted.words, true);
    },
    need: (rows) => {
      needed = rows;
      void pump();
    },
    heard: (report) => {
      show({ report });
    },
    between: async (run) => {
      if (asking)
        await new Promise<void>((resolve) => {
          turns.push(resolve);
        });
      asking = true;
      try {
        return await run();
      } finally {
        yieldTurn();
      }
    },
  };
}
