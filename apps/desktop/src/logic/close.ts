// 窓を閉じる (アプリを終える) ときの手順。React にも Tauri にも時計にも依存しない (頼むことは引数で受け取る)。
//
// 赤いボタン・⌘W・⌘Q は、どれもここへ来る。終えるのは、終える依頼 (`quit`。CLI の `aoto --live quit [--discard]` と同じもの)
// が通ったときだけで、保存していない変更を捨てるのは、人が「保存しない」を選んで `discard` を付けた依頼だけ。
import type { View } from "../types";
import type { Laid } from "./layFirst";
import { drained, isStillWriting, lately, newOperation, within, written, type Operation } from "./closeWait";
import type { Delivery, Pending, Tally } from "./outbox";
import { READ_WAIT_MS, whyNot } from "./refusal";
import { stated, type Stated } from "./premiseFiles";
import { believedOf, expecting, type DocumentRequest } from "./request";

/**
 * 閉じる前に、送った操作が終わるのを待つ、いちばん長い時間 (ミリ秒)。答えの返らない依頼は、列のほうが
 * 10 秒で待つのをやめる (src/logic/outbox.ts の `ANSWER_TIMEOUT_MS`) ので、ふつうは、それより先には来ない。
 */
export const CLOSE_WAIT_MS = 15_000;

/**
 * 終える依頼が通ってから、アプリが終わるのを待つ、いちばん長い時間 (ミリ秒)。アプリの側は、これより先に
 * 終えるのをあきらめて、また依頼を受ける (src-tauri/src/closing.rs)。
 */
export const EXIT_WAIT_MS = 10_000;

/** 断られたあと、読み直して確かめ直す回数の上限 (CLI が編集し続けていても、止まる)。 */
const MAX_ROUNDS = 3;

/**
 * 閉じる手順の、いまの段。
 *
 * - `reading`: アプリのいまの状態を読んでいる。
 * - `waiting`: 送った操作・待っている操作が終わるのを待っている (何も捨てない)。
 * - `unfinished`: 待ったが、閉じていない。`timeout` は、時間までに終わらなかった。`lost` は、待つあいだに
 *   送られなかった・断られた・答えの無い操作があった。どちらも、数を出して、人に決めてもらう。
 * - `confirm`: 保存していない変更がある。保存する・保存しない・やめるを選んでもらう。`error` は、直前の終了が
 *   通らなかった理由か、録っていた演奏を曲に並べられなかった理由 (それだけなら、`dirty` は偽)。
 * - `working`: 保存か、終える依頼の答えを待っている。`late` は、保存が長びいている: 閉じるのをやめられる (保存は続く)。
 * - `closed`: 終える依頼が通った (アプリが窓を閉じる)。
 * - `aborted`: 閉じるのをやめた。`reason` は、その理由。もう 1 度閉じれば、はじめから確かめる。
 */
export type CloseState =
  | { phase: "idle" }
  | { phase: "reading" }
  | { phase: "waiting"; pending: number }
  | { phase: "unfinished"; cause: "timeout"; pending: number }
  | { phase: "unfinished"; cause: "lost"; unsent: number; refused: number; unknown: number }
  | { phase: "confirm"; path: string | null; dirty: boolean; error: string | null }
  | { phase: "working"; doing: "saving" | "closing"; late?: true }
  | { phase: "closed" }
  | { phase: "aborted"; reason: string };

export const NOT_CLOSING: CloseState = { phase: "idle" };

/** ダイアログで選べること。 */
export type CloseChoice = "save" | "discard" | "cancel" | "wait" | "proceed";

/** 終える依頼。保存していない変更を捨てるのは、`discard` を付けたものだけ。見ていた文書と revision を前提にする。 */
const quitRequest = (seen: View, discard: boolean): DocumentRequest => ({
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
  send: (seen: View, request: Stated | null) => Promise<Delivery>;
  /** 録っている演奏かノートがあれば、終えて文書に入れる (src/logic/layFirst.ts)。 */
  lay: (view: View) => Promise<Laid>;
  /** 保存の依頼を作る (保存先が無ければ、選んでもらう)。選ぶのをやめたら null。 */
  saveRequest: (seen: View) => Promise<DocumentRequest | null>;
  /**
   * 保存が競合として断られた。どうするかを選んでもらう (src/logic/conflict.ts)。保存できたら、そのあとの表示。
   * 保存しなかったら null。
   */
  resolve: (seen: View, delivery: Delivery) => Promise<View | null>;
  /** 手順が始まる。ほかに出ているダイアログを、何もせずに閉じる。 */
  takeOver: () => void;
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
  operation: Operation;
  alive: () => boolean;
  set: (state: CloseState) => void;
  /** 保存していない変更がある。尋ねる (`error` は、ここへ戻ってきた理由)。 */
  ask: (view: View, error: string | null) => void;
}

const abort = (run: Run, reason: string) => {
  run.set({ phase: "aborted", reason });
};

/** 断られた理由が、「見ていた状態が違った」だと、はっきり分かっているか。それなら、何も実行されていない。 */
const outdated = (delivery: Delivery): boolean =>
  delivery.sent &&
  !delivery.outcome.ok &&
  (delivery.outcome.refusal.kind === "stale" || delivery.outcome.refusal.kind === "unsaved");

/** 直前の終える依頼が断られて、決め直しに来た。 */
interface Refused {
  /** そのとき見ていた文書。別の文書に替わっていたら、決め直さない (名前は、起動ごとにも違う)。 */
  document: View["document"];
  why: string;
  rounds: number;
}

/**
 * 終える依頼を送る。見ていた状態が違ったと断られたときだけ、読み直して決め直す。成否が分からないときなどは、
 * 送り直さずに、閉じるのをやめる (通っていれば、アプリは終わる)。
 */
async function quit(run: Run, view: View, discard: boolean, rounds: number): Promise<void> {
  run.set({ phase: "working", doing: "closing" });
  const delivery = await run.deps.send(view, stated(quitRequest(view, discard), view, view));
  if (!run.alive()) return;
  if (delivery.sent && delivery.outcome.ok) {
    run.set({ phase: "closed" });
    run.deps.after(EXIT_WAIT_MS, () => {
      if (run.alive()) abort(run, "アプリを終えられませんでした");
    });
  } else if (outdated(delivery)) {
    await decide(run, { document: view.document, why: whyNot(delivery), rounds: rounds + 1 });
  } else {
    abort(run, whyNot(delivery));
  }
}

/** いまの状態を読んで、終えるか、尋ねるかを決める。`refused` は、直前の終える依頼が断られて、ここへ戻ってきたとき。 */
async function decide(run: Run, refused: Refused | null = null): Promise<void> {
  run.set({ phase: "reading" });
  const read = await within(run.deps.after, READ_WAIT_MS, run.deps.read());
  if (!run.alive()) return;
  if (read === null) {
    abort(run, "アプリから答えがありません");
    return;
  }
  const { value: seen } = read;
  if (seen === null) {
    abort(run, "アプリのいまの状態を読めませんでした (理由は、下の帯に出ています)");
    return;
  }
  if (refused !== null && seen.document !== refused.document) {
    abort(run, "尋ねているあいだに、別の文書に替わりました。もう 1 度閉じてください");
    return;
  }
  const { view, problem } = await run.deps.lay(seen);
  if (!run.alive()) return;
  if (view.dirty || problem !== null) {
    run.ask(view, problem ?? refused?.why ?? null);
  } else if (refused !== null && refused.rounds > MAX_ROUNDS) {
    // CLI が編集し続けている。
    abort(run, refused.why);
  } else {
    await quit(run, view, false, refused?.rounds ?? 0);
  }
}

/**
 * 送った操作・待っている操作が終わるのを待ってから、決める。閉じるために操作を捨てることはしない。
 * 列がもう空でも、行く末の合計は必ず見る (前に待ったときの時間が切れたあとで、断られたかもしれない)。
 */
async function settle(run: Run): Promise<void> {
  const pending = () => {
    const { queued, unanswered } = run.deps.pending();
    return queued + unanswered;
  };
  run.set(pending() === 0 ? { phase: "reading" } : { phase: "waiting", pending: pending() });
  const waited = await within(run.deps.after, CLOSE_WAIT_MS, drained(run.deps, run.operation));
  if (!run.alive()) return;
  const { unsent, refused, unknown } = run.operation.total;
  if (waited === null) run.set({ phase: "unfinished", cause: "timeout", pending: pending() });
  else if (pending() > 0) await settle(run);
  else if (unsent + refused + unknown > 0) run.set({ phase: "unfinished", cause: "lost", unsent, refused, unknown });
  else await decide(run);
}

/** 保存 `waited` を待つ。長びいたら、閉じるのをやめられるようにする。 */
const patiently = <T>(run: Run, waited: Promise<T>): Promise<T> =>
  lately(run.deps.after, waited, () => {
    if (run.alive()) run.set({ phase: "working", doing: "saving", late: true });
  });

/**
 * 保存してから、終える。競合として断られたら、どうするかを選んでもらい、保存できたときだけ終える。
 * 前の保存がまだ書いていれば、済むのを待って、残った変更があるときだけ、もう 1 度保存する。
 * 保存が通ったと分からなければ、終えるのをやめて、理由を出す。
 */
async function save(run: Run, view: View): Promise<void> {
  run.set({ phase: "working", doing: "saving" });
  const request = await run.deps.saveRequest(view);
  if (!run.alive()) return;
  if (request === null) {
    // 保存先を選ぶのをやめた。尋ねたところへ戻る。
    run.ask(view, null);
    return;
  }
  const delivery = await patiently(run, run.deps.send(view, stated(request, view, view)));
  if (!run.alive()) return;
  if (isStillWriting(delivery)) {
    const now = await patiently(run, written(run.deps, run.alive, view));
    if (!run.alive()) return;
    if (now === null) abort(run, "保存が済むのを待つあいだに、別の文書に替わったか、いまの状態を読めなくなりました");
    else await (now.dirty ? save(run, now) : quit(run, now, false, 0));
  } else if (delivery.sent && delivery.outcome.ok) await quit(run, delivery.outcome.view, false, 0);
  else if (delivery.sent && !delivery.outcome.ok && delivery.outcome.refusal.kind === "conflict") {
    const saved = await run.deps.resolve(view, delivery);
    if (!run.alive()) return;
    // 保存しなかったのは、そのダイアログで選んだこと。もう 1 度は尋ねずに、開いたままにする。
    if (saved === null) run.set(NOT_CLOSING);
    else await quit(run, saved, false, 0);
  } else abort(run, `保存できませんでした: ${whyNot(delivery)}`);
}

/**
 * 閉じる手順。
 *
 * 1. 送った操作・待っている操作があれば、終わるのを待つ ({@link CLOSE_WAIT_MS} まで。待っていることを出す)。
 *    待つあいだに送られなかった・断られた・答えの無い操作があったら、閉じずに数を出す。時間までに終わらなくても、
 *    閉じずに数を出す。待ち直しても、数は、窓を閉じようとしたときからの合計。**閉じるために操作を捨てることはしない。**
 * 2. アプリのいまの状態を読む ({@link READ_WAIT_MS} まで)。保存していない変更が無ければ、終える依頼を送る。
 *    録っている演奏があれば、先に終えて曲に並べる ({@link CloseDeps.lay}): 演奏も、保存していない変更になる。
 * 3. あれば、尋ねる。保存 → 保存の依頼 (保存先が無ければ、選んでもらう) が通ってから、終える依頼。競合として断られたら、
 *    どうするかを選んでもらい ({@link CloseDeps.resolve})、保存できたときだけ続ける。ほかの理由で通らなければ、
 *    閉じるのをやめて理由を出す。保存しない → `discard` を付けた終える依頼。やめる → 何もしない。
 * 4. 終える依頼が、見ていた状態が違うと断られたら (`stale` / `unsaved`。見ていたあとに CLI が編集した、など)、同じ文書の
 *    ままなら、読み直して 2 から。ほかの理由・成否が分からないときは、送り直さず、閉じるのをやめて理由を出す。
 */
export function createCloser(deps: CloseDeps): Closer {
  let state: CloseState = NOT_CLOSING;
  /** 尋ねたときに見ていた表示 (`confirm` のあいだ)。 */
  let seen: View | null = null;
  /** 手順が進むたびに増える。 */
  let turn = 0;
  let operation = newOperation();

  const set = (next: CloseState) => {
    if (state.phase === "reading" && next.phase === "reading") return;
    state = next;
    deps.show(next);
  };

  const start = (step: (run: Run) => Promise<void>) => {
    turn += 1;
    const mine = turn;
    const run: Run = {
      deps,
      operation,
      alive: () => turn === mine,
      set,
      ask(view, error) {
        seen = view;
        set({ phase: "confirm", path: view.path, dirty: view.dirty, error });
      },
    };
    // 途中で投げられたら (アプリに届かない、など)、閉じるのをやめる。黙って閉じない。
    step(run).catch((error: unknown) => {
      if (run.alive()) {
        abort(run, `手順の途中で失敗しました: ${error instanceof Error ? error.message : String(error)}`);
      }
    });
  };

  return {
    request() {
      if (state.phase !== "idle" && state.phase !== "aborted") return;
      deps.takeOver();
      operation = newOperation();
      start(settle);
    },
    choose(choice) {
      if (state.phase === "idle" || state.phase === "closed") return;
      if (state.phase === "working" && state.late !== true) return;
      if (choice === "cancel") {
        turn += 1;
        set(NOT_CLOSING);
      } else if (state.phase === "unfinished") {
        if (choice === "wait" && state.cause === "timeout") start(settle);
        // 通らなかった操作を見たうえで、閉じると決めた。
        if (choice === "proceed" && state.cause === "lost") start(decide);
      } else if (state.phase === "confirm" && seen !== null) {
        const view = seen;
        if (choice === "save") start((run) => save(run, view));
        if (choice === "discard" || (choice === "proceed" && !view.dirty)) start((run) => quit(run, view, true, 0));
      }
    },
  };
}
