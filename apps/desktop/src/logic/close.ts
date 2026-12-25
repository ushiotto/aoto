// 窓を閉じる (アプリを終える) ときの手順。React にも Tauri にも時計にも依存しない (頼むことは引数で受け取る)。
//
// 赤いボタン・⌘W・⌘Q は、どれもここへ来る。終えるのは、終える依頼 (`quit`。CLI の `aoto --live quit [--discard]` と同じもの)
// が通ったときだけで、保存していない変更を捨てるのは、人が「保存しない」を選んで `discard` を付けた依頼だけ。
import type { Request, View } from "../types";
import type { Delivery, Pending, Tally } from "./outbox";
import { refusalText } from "./refusal";
import { believedOf, expecting } from "./request";

/**
 * 閉じる前に、送った操作が終わるのを待つ、いちばん長い時間 (ミリ秒)。答えの返らない依頼は、列のほうが
 * 10 秒で待つのをやめる (src/logic/outbox.ts の `ANSWER_TIMEOUT_MS`) ので、ふつうは、それより先には来ない。
 */
export const CLOSE_WAIT_MS = 15_000;

/** 断られたあと、読み直して確かめ直す回数の上限 (CLI が編集し続けていても、止まる)。 */
const MAX_ROUNDS = 3;

/**
 * 閉じる手順の、いまの段。
 *
 * - `waiting`: 送った操作・待っている操作が終わるのを待っている (何も捨てない)。
 * - `unfinished`: 待ったが、閉じていない。`timeout` は、時間までに終わらなかった。`lost` は、待つあいだに
 *   送られなかった・断られた操作があった。どちらも、数を出して、人に決めてもらう。
 * - `confirm`: 保存していない変更がある。保存する・保存しない・やめるを選んでもらう。`error` は、直前の保存・終了が
 *   通らなかった理由。
 * - `working`: 保存か、終える依頼の答えを待っている。
 * - `closed`: 終える依頼が通った (アプリが窓を閉じる)。
 */
export type CloseState =
  | { phase: "idle" }
  | { phase: "waiting"; pending: number }
  | { phase: "unfinished"; cause: "timeout"; pending: number }
  | { phase: "unfinished"; cause: "lost"; unsent: number; refused: number }
  | { phase: "confirm"; path: string | null; error: string | null }
  | { phase: "working"; doing: "saving" | "closing" }
  | { phase: "closed" };

export const NOT_CLOSING: CloseState = { phase: "idle" };

/** ダイアログで選べること。 */
export type CloseChoice = "save" | "discard" | "cancel" | "wait" | "proceed";

/** 終える依頼。保存していない変更を捨てるのは、`discard` を付けたものだけ。見ていた文書と revision を前提にする。 */
const quitRequest = (seen: View, discard: boolean): Request => ({
  op: "quit",
  discard,
  ...expecting(believedOf(seen)),
});

/** 閉じる手順が、外に頼むこと。 */
export interface CloseDeps {
  /** いま列にある依頼の数。 */
  pending: () => Pending;
  /** 列が空になるのを待つ。 */
  idle: () => Promise<Tally>;
  /** `ms` ミリ秒たったら `run` を呼ぶ。戻り値を呼ぶと、やめる。 */
  after: (ms: number, run: () => void) => () => void;
  /** アプリのいまの状態を読む。読めなければ null (理由は、下の帯に出る)。 */
  read: () => Promise<View | null>;
  /** 依頼を、ほかの操作と同じ列で送り、結果を下の帯に出す。前提は、`seen` だけ。 */
  send: (seen: View, request: Request) => Promise<Delivery>;
  /** 保存の依頼を作る (保存先が無ければ、選んでもらう)。選ぶのをやめたら null。 */
  saveRequest: (seen: View) => Promise<Request | null>;
  /** いまの段を画面に出す。 */
  show: (state: CloseState) => void;
}

export interface Closer {
  /** 窓を閉じようとした (赤いボタン・⌘W・⌘Q)。手順の途中なら、何もしない。 */
  request: () => void;
  /** ダイアログで選んだ。いまの段で選べないものは、何もしない。 */
  choose: (choice: CloseChoice) => void;
}

/** 手順の 1 回の続き。待っているあいだに、やめた・選び直したら、`alive` が false になり、古い続きは何もしない。 */
interface Run {
  deps: CloseDeps;
  alive: () => boolean;
  set: (state: CloseState) => void;
  /** 保存していない変更がある。尋ねる (`error` は、ここへ戻ってきた理由)。 */
  ask: (view: View, error: string | null) => void;
}

/** 依頼が通らなかった理由 (ダイアログに出す)。 */
function whyNot(delivery: Delivery): string {
  if (!delivery.sent) return "前の操作が通らなかったので、送っていません";
  return delivery.outcome.ok ? "" : refusalText(delivery.outcome.refusal);
}

/** 列が空になったら、その行く末の数。時間までに空にならなければ null。 */
const drained = (deps: CloseDeps): Promise<Tally | null> =>
  new Promise((resolve) => {
    const cancel = deps.after(CLOSE_WAIT_MS, () => {
      resolve(null);
    });
    const wait = async () => {
      const tally = await deps.idle();
      cancel();
      resolve(tally);
    };
    void wait();
  });

/** 終える依頼を送る。通らなければ、読み直して決め直す。 */
async function quit(run: Run, view: View, discard: boolean, rounds: number): Promise<void> {
  run.set({ phase: "working", doing: "closing" });
  const delivery = await run.deps.send(view, quitRequest(view, discard));
  if (!run.alive()) return;
  if (delivery.sent && delivery.outcome.ok) run.set({ phase: "closed" });
  else await decide(run, whyNot(delivery), rounds + 1);
}

/** いまの状態を読んで、終えるか、尋ねるかを決める。`error` は、ここへ戻ってきた理由 (直前の依頼が通らなかった)。 */
async function decide(run: Run, error: string | null = null, rounds = 0): Promise<void> {
  const view = await run.deps.read();
  if (!run.alive()) return;
  // 読めない・断られ続ける (CLI が編集し続けている) なら、閉じるのをやめる (理由は、下の帯に出ている)。
  if (view === null || (!view.dirty && rounds > MAX_ROUNDS)) run.set(NOT_CLOSING);
  else if (view.dirty) run.ask(view, error);
  else await quit(run, view, false, rounds);
}

/** 送った操作・待っている操作が終わるのを待ってから、決める。閉じるために操作を捨てることはしない。 */
async function settle(run: Run): Promise<void> {
  const before = run.deps.pending();
  if (before.queued + before.unanswered === 0) {
    await decide(run);
    return;
  }
  run.set({ phase: "waiting", pending: before.queued + before.unanswered });
  const tally = await drained(run.deps);
  if (!run.alive()) return;
  if (tally === null) {
    const left = run.deps.pending();
    run.set({ phase: "unfinished", cause: "timeout", pending: left.queued + left.unanswered });
  } else if (tally.unsent + tally.refused > 0) {
    run.set({ phase: "unfinished", cause: "lost", unsent: tally.unsent, refused: tally.refused });
  } else {
    await decide(run);
  }
}

/** 保存してから、終える。保存できなければ、閉じずに理由を出す。 */
async function save(run: Run, view: View): Promise<void> {
  run.set({ phase: "working", doing: "saving" });
  const request = await run.deps.saveRequest(view);
  if (!run.alive()) return;
  if (request === null) {
    // 保存先を選ぶのをやめた。尋ねたところへ戻る。
    run.ask(view, null);
    return;
  }
  const delivery = await run.deps.send(view, request);
  if (!run.alive()) return;
  if (delivery.sent && delivery.outcome.ok) await quit(run, delivery.outcome.view, false, 0);
  else await decide(run, whyNot(delivery), 1);
}

/**
 * 閉じる手順。
 *
 * 1. 送った操作・待っている操作があれば、終わるのを待つ ({@link CLOSE_WAIT_MS} まで。待っていることを出す)。
 *    待つあいだに送られなかった・断られた操作があったら、閉じずに数を出す。時間までに終わらなくても、閉じずに数を出す。
 *    **閉じるために操作を捨てることはしない。**
 * 2. アプリのいまの状態を読む。保存していない変更が無ければ、終える依頼を送る。
 * 3. あれば、尋ねる。保存 → 保存の依頼 (保存先が無ければ、選んでもらう) が通ってから、終える依頼。通らなければ、
 *    閉じずに理由を出す。保存しない → `discard` を付けた終える依頼。やめる → 何もしない。
 * 4. 終える依頼が断られたら (見ていたあとに CLI が編集した、など)、読み直して 2 から。
 */
export function createCloser(deps: CloseDeps): Closer {
  let state: CloseState = NOT_CLOSING;
  /** 尋ねたときに見ていた表示 (`confirm` のあいだ)。 */
  let seen: View | null = null;
  /** 手順が進むたびに増える。 */
  let turn = 0;

  const set = (next: CloseState) => {
    state = next;
    deps.show(next);
  };

  const start = (step: (run: Run) => Promise<void>) => {
    turn += 1;
    const mine = turn;
    const run: Run = {
      deps,
      alive: () => turn === mine,
      set,
      ask(view, error) {
        seen = view;
        set({ phase: "confirm", path: view.path, error });
      },
    };
    // 途中で投げられたら (アプリに届かない、など)、閉じるのをやめる。黙って閉じない。
    step(run).catch(() => {
      if (run.alive()) set(NOT_CLOSING);
    });
  };

  return {
    request() {
      if (state.phase === "idle") start(settle);
    },
    choose(choice) {
      if (state.phase === "idle" || state.phase === "working" || state.phase === "closed") return;
      if (choice === "cancel") {
        turn += 1;
        set(NOT_CLOSING);
      } else if (state.phase === "unfinished") {
        if (choice === "wait" && state.cause === "timeout") start(settle);
        if (choice === "proceed" && state.cause === "lost") start(decide);
      } else if (state.phase === "confirm" && seen !== null) {
        const view = seen;
        if (choice === "save") start((run) => save(run, view));
        if (choice === "discard") start((run) => quit(run, view, true, 0));
      }
    },
  };
}
