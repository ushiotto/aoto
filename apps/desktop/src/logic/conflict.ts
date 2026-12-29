// 保存の競合を、見て、選んでもらう手順。React にも Tauri にも時計にも依存しない (頼むことは引数で受け取る)。
//
// 保存は、いつも「上書きする」とは言わずに送る。断られたら (`conflict`)、そのときディスクにあった版を見せて、選んでもらう。
// 置き換える依頼には、見せた版の指紋を書く。アプリは、ファイルがいまもその版のときだけ置き換える。違えば、また断られ、
// 新しい版を見せて、選び直してもらう。1 度断られたあとの置き換えは、ボタン 1 つでは送らず、別の段で確かめる:
// 押し直した (ダブルクリックの 2 打目が、同じ場所に出たボタンに当たった) だけで、いま現れた版に同意したことにしない。
import type { FileIdentity, Refusal, View } from "../types";
import type { DialogOperations } from "./closeDialog";
import type { After } from "./closeWait";
import type { Delivery } from "./outbox";
import { whyNot } from "./refusal";
import { stated, type Stated } from "./premiseFiles";
import { openRequest, saveRequest, type FileRequest } from "./request";
import { createSteps, readNow, UNREADABLE } from "./steps";
import { isNewer } from "./viewOrder";

/** 断られた保存 1 つ。 */
export interface Situation {
  /** 保存を頼んだときに見ていた表示。 */
  seen: View;
  /** 保存先。 */
  path: string;
  /** ディスクで見つかった版。ファイルが無ければ (消えた・移された) null。 */
  found: FileIdentity | null;
  /** 保存先が、いま開いているファイルか。違えば、別の場所へ保存しようとして、そこにファイルがあった。 */
  own: boolean;
  /** 選んでもらっているあいだに、ファイルがまた変わったか。 */
  again: boolean;
  /** このダイアログで選んだことが、もう 1 度は断られているか。断られていれば、置き換えるのは、確かめてから。 */
  renewed: boolean;
}

type Doing = "overwriting" | "saving" | "reopening";

/**
 * 手順の、いまの段。
 *
 * - `choose`: 見つかった版を見せて、選んでもらっている。`error` は、直前に選んだことが通らなかった理由。
 * - `reopen`: 開き直すと、保存していない編集が失われる。確かめている (`fresh` は、そのとき見ていた表示)。
 * - `replace`: 断られたあとで、いまディスクにある版を置き換えるかを、確かめている。
 * - `working`: 選んだことを、実行している。
 */
export type ConflictState =
  | { phase: "idle" }
  | { phase: "choose"; at: Situation; error: string | null }
  | { phase: "reopen"; at: Situation; fresh: View }
  | { phase: "replace"; at: Situation }
  | { phase: "working"; doing: Doing };

export const NO_CONFLICT: ConflictState = { phase: "idle" };

export type ConflictChoice = "overwrite" | "overwrite_renewed" | "elsewhere" | "reopen" | "reopen_discard" | "cancel";

/** どのボタンが、キーの登録簿のどの操作か。 */
export const CONFLICT_OPERATIONS: DialogOperations<ConflictChoice> = {
  overwrite: "conflict_overwrite",
  overwrite_renewed: "conflict_overwrite",
  elsewhere: "conflict_elsewhere",
  reopen: "conflict_reopen",
  reopen_discard: "conflict_reopen",
  cancel: "cancel",
};

/** 手順が、外に頼むこと。 */
export interface ConflictDeps {
  after: After;
  /** アプリのいまの状態を読む。読めなければ null。 */
  read: () => Promise<View | null>;
  /** 依頼を、ほかの操作と同じ列で送り、結果を下の帯に出す。前提は、`seen` だけ。 */
  send: (seen: View, request: Stated | null) => Promise<Delivery>;
  /** 保存先を選んでもらう。やめたら null。 */
  pick: (current: string | null) => Promise<string | null>;
  /** いまの段を画面に出す。 */
  show: (state: ConflictState) => void;
}

export interface Conflicts {
  /**
   * 保存の結果 (`delivery`) が競合なら、ダイアログを出し、片づくまで待つ。返すのは、この手順で保存できたときの表示。
   * 保存しなかった (やめた、開き直した)・競合ではなかったなら null。
   */
  resolve: (seen: View, delivery: Delivery) => Promise<View | null>;
  /** ダイアログで選んだ。いまの段で選べないものは、何もしない。 */
  choose: (choice: ConflictChoice) => void;
  /** 新しい表示が描かれた。選ぶ意味がなくなっていたら (別の文書に替わった、画面の外から保存された)、ダイアログを閉じる。 */
  see: (view: View) => void;
  /** 何もせずに閉じる (窓を閉じる手順が始まった)。 */
  dismiss: () => void;
}

/** `now` を見たあとでは、`seen` での保存の断りについて選んでもらう意味がないか。 */
function superseded(seen: View, now: View | null): boolean {
  if (now === null) return false;
  if (now.document !== seen.document) return true;
  return isNewer(now, seen) && (now.path !== seen.path || (seen.dirty && !now.dirty));
}

/** 保存の競合として断られたなら、その断り。 */
function conflictIn(delivery: Delivery): { path: string; refusal: Refusal } | null {
  if (!delivery.sent || delivery.outcome.ok || delivery.outcome.refusal.kind !== "conflict") return null;
  const { request, outcome } = delivery;
  return request.op === "save" && request.path !== null ? { path: request.path, refusal: outcome.refusal } : null;
}

/** 何も変わっていないと分かっている断り。同じ場面のまま、選び直してもらえる。 */
const RETRY: ReadonlySet<Refusal["kind"]> = new Set(["rejected", "stale", "locked", "job_running", "cancelled"]);

const sameVersion = (a: FileIdentity | null, b: FileIdentity | null): boolean =>
  a?.sha256 === b?.sha256 && a?.bytes === b?.bytes;

/** 断りから、選んでもらう場面を作る。`before` は、その前に見せていた場面。 */
function situationOf(seen: View, { path, refusal }: { path: string; refusal: Refusal }, before?: Situation): Situation {
  const found = refusal.found ?? null;
  const again = before?.path === path && (before.again || !sameVersion(before.found, found));
  return { seen, path, found, own: path === seen.path, again, renewed: before !== undefined };
}

/** 送った依頼の結果で決まる、次の段。片づいたなら、保存できたときの表示 (`saved`)。`latest` は、最後に描かれた表示。 */
function afterAnswer(
  at: Situation,
  fresh: View,
  latest: View | null,
  delivery: Delivery,
): Extract<ConflictState, { phase: "choose" }> | { saved: View | null } {
  const conflict = conflictIn(delivery);
  if (delivery.sent && delivery.outcome.ok)
    return { saved: delivery.request.op === "save" ? delivery.outcome.view : null };
  if (superseded(fresh, latest)) return { saved: null };
  if (conflict !== null) return { phase: "choose", at: situationOf(fresh, conflict, at), error: null };
  if (!delivery.sent || (!delivery.outcome.ok && RETRY.has(delivery.outcome.refusal.kind)))
    return { phase: "choose", at: { ...at, renewed: true }, error: whyNot(delivery) };
  // 実行されたかもしれない・終えるところ。見せている場面は、もう正しくない。理由は、下の帯に出ている。
  return { saved: null };
}

export function createConflicts(deps: ConflictDeps): Conflicts {
  let state: ConflictState = NO_CONFLICT;
  /** 最後に描かれた表示。 */
  let latest: View | null = null;
  const steps = createSteps();
  let settle: ((saved: View | null) => void) | null = null;

  const set = (next: ConflictState) => {
    state = next;
    deps.show(next);
  };
  const end = (saved: View | null) => {
    steps.cancel();
    const settled = settle;
    settle = null;
    if (state.phase !== "idle") set(NO_CONFLICT);
    settled?.(saved);
  };

  /** 送った依頼の結果で、次の段へ進む。 */
  const conclude = (at: Situation, fresh: View, delivery: Delivery) => {
    const next = afterAnswer(at, fresh, latest, delivery);
    if ("saved" in next) end(next.saved);
    else set(next);
  };
  /** 段を 1 つ進める。途中で投げられたら (アプリに届かない、など)、選ぶところへ戻って理由を出す。 */
  const start = (at: Situation, doing: Doing, step: (alive: () => boolean) => Promise<void>) => {
    set({ phase: "working", doing });
    steps.start(step, (error) => {
      set({ phase: "choose", at, error });
    });
  };

  /** `fresh` を前提に送り、結果で次の段を決める。 */
  const deliver = async (at: Situation, fresh: View, request: FileRequest, alive: () => boolean) => {
    const delivery = await deps.send(fresh, stated(request, at.seen, fresh));
    if (alive()) conclude(at, fresh, delivery);
  };

  /**
   * いまの状態を読み、それを前提にした依頼を `build` で作って送る (null なら、送らない)。
   * 読めない・選ぶ意味がなくなっていたら、選ぶところへ戻るか、閉じる。
   */
  const sendFresh = async (at: Situation, alive: () => boolean, build: (fresh: View) => FileRequest | null) => {
    const fresh = await readNow(deps);
    if (!alive()) return;
    if (fresh === null) set({ phase: "choose", at, error: UNREADABLE });
    else if (superseded(at.seen, fresh)) end(null);
    else {
      const request = build(fresh);
      if (request !== null) await deliver(at, fresh, request, alive);
    }
  };

  /** 見せた版 (`at.found`) だけを置き換える。 */
  const overwrite = (at: Situation, found: FileIdentity) => {
    start(at, "overwriting", (alive) => sendFresh(at, alive, (fresh) => saveRequest(fresh, at.path, found)));
  };

  const elsewhere = (at: Situation) => {
    start(at, "saving", async (alive) => {
      const path = await deps.pick(at.path);
      if (!alive()) return;
      if (path === null) set({ phase: "choose", at, error: null });
      else await sendFresh(at, alive, (fresh) => saveRequest(fresh, path));
    });
  };

  const reopen = (at: Situation) => {
    start(at, "reopening", (alive) =>
      sendFresh(at, alive, (fresh) => {
        if (!fresh.dirty) return openRequest(fresh, at.path);
        set({ phase: "reopen", at, fresh });
        return null;
      }),
    );
  };

  return {
    resolve(seen, delivery) {
      const conflict = conflictIn(delivery);
      if (conflict === null || superseded(seen, latest)) return Promise.resolve(null);
      end(null);
      return new Promise((resolve) => {
        settle = resolve;
        set({ phase: "choose", at: situationOf(seen, conflict), error: null });
      });
    },
    choose(choice) {
      if (state.phase === "choose") {
        const { at } = state;
        if (choice === "cancel") end(null);
        else if (choice === "elsewhere") elsewhere(at);
        else if (choice === "overwrite" && at.found !== null) {
          if (at.renewed) set({ phase: "replace", at });
          else overwrite(at, at.found);
        } else if (choice === "reopen" && at.own && at.found !== null) reopen(at);
      } else if (choice === "cancel" && "at" in state) set({ phase: "choose", at: state.at, error: null });
      else if (state.phase === "replace") {
        const { at } = state;
        if (choice === "overwrite_renewed" && at.found !== null) overwrite(at, at.found);
      } else if (state.phase === "reopen") {
        const { at, fresh } = state;
        // 確かめたときに見ていた状態を前提にする: そのあとの編集は、確かめていないので、捨てずに断られる。
        if (choice === "reopen_discard")
          start(at, "reopening", (alive) => deliver(at, fresh, openRequest(fresh, at.path), alive));
      }
    },
    see(view) {
      if (latest !== null && !isNewer(view, latest)) return;
      latest = view;
      if ("at" in state && superseded(state.at.seen, view)) end(null);
    },
    dismiss() {
      if (state.phase !== "idle") end(null);
    },
  };
}
