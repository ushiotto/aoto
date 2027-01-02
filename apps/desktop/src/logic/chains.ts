// 続けて出した自分の依頼のつながり: 次の依頼が何を前提にするか。決まりの全体は src/logic/outbox.ts の `createOutbox`。
import type { Request, View } from "../types";
import { withLists } from "./toldLists";
import { isNewer } from "./viewOrder";

/**
 * 続けて出した自分の依頼のつながり。`base` は、その最後の依頼が通ったあとの表示 (まだ無ければ、始めたときの表示)。
 * `alone` なら、始めたときに見ていたものだけを前提にする (`Outbox.send` の `fresh`): ほかのつながりの続きにしない。
 */
export interface Chain {
  base: View;
  alone: boolean;
}

/**
 * 自分の依頼 `request` が通って `view` になったとき、つながり `later` が見ていたのは、その前か、あとの状態か (読みの答えや知らせが、答えより
 * 先に描かれていた)。前提にした revision から `view` までに、ほかの誰かの変更は入っていない。前提の無い依頼と、その範囲の外は、そう言えない。
 */
function sawOwnOnly({ alone, base }: Chain, request: Request, view: View): boolean {
  const from = "expected_revision" in request ? request.expected_revision : undefined;
  if (alone || typeof from !== "number" || base.document !== view.document) return false;
  return from <= base.revision && base.revision <= view.revision;
}

export interface Chains {
  /** 表示 `seen` を見て押した依頼の入るつながり。 */
  enter: (seen: View, fresh: boolean) => Chain;
  /** つながり `own` の依頼 `request` が通って、`view` まで進んだ。自分の結果だけを見て始まったつながりの依頼 (`waiting`) は、続きに戻す。 */
  advance: (own: Chain, request: Request, view: View, waiting: readonly { chain: Chain | null }[]) => void;
}

export function createChains(): Chains {
  let latest: Chain | null = null;
  return {
    enter(seen, fresh) {
      const isApart = fresh || latest?.base.document !== seen.document || isNewer(seen, latest.base);
      if (latest === null || isApart) latest = { base: seen, alone: fresh };
      // つながりの続きでも、始めたあとに読めた並びは足す (同じ番号なら、同じ中身)。足さないと、見えているものを「分からない」と断り続ける。
      else latest.base = withLists(latest.base, seen);
      return latest;
    },
    advance(own, request, view, waiting) {
      // 止める依頼は前提を持たない (src/logic/silencing.ts の `unconditional`) ので、答えに、ほかの誰かの編集が入っていることがある。
      // 見て押したものではないので、続きの前提にしない。止めても revision は進まないので、ふつうの続きは、前のままの前提で通る。
      if (request.op === "dispatch" && !("expected_revision" in request)) return;
      own.base = view;
      const joined = (later: Chain) => (sawOwnOnly(later, request, view) ? own : later);
      for (const entry of waiting) entry.chain &&= joined(entry.chain);
      latest &&= joined(latest);
    },
  };
}

/** 最後に通った、文書の外の依頼 (`Outbox.aside`) の答え。 */
export function createAnswered(): { latest: () => View | null; remember: (view: View) => void } {
  let latest: View | null = null;
  return {
    latest: () => latest,
    remember(view) {
      // 追い越した停止の答えは、先に頼んだ依頼の答えより新しいことがある。同じ番号なら、あとに届いたもの (設定は、番号を進めない)。
      if (latest === null || !isNewer(latest, view)) latest = view;
    },
  };
}
