// プリセットの操作 1 つを、送るところ。React にも Tauri にも依存しない。
import type { View } from "../types";
import { within, type After } from "./closeWait";
import type { Fate } from "./line";
import type { Delivery } from "./outbox";
import { objection, stated, type Stated } from "./premiseFiles";
import { READ_WAIT_MS, whyNot } from "./refusal";
import type { DocumentRequest } from "./request";

/** 外に頼むこと。 */
export interface Attempting {
  /** アプリのいまの状態を読む。 */
  read: () => Promise<View | null>;
  /** 文書の依頼を、ほかの操作と同じ列で送り、終わりまで待って、結果を下の帯に出す。 */
  sendFile: (current: View, request: Stated | null, counted?: boolean) => Promise<Delivery>;
  /** 送らなかった理由を、下の帯に出す: 文書が替わると、欄は閉じている。 */
  failed: (error: string) => void;
  after: After;
}

/** 通ったなら、送る直前と終わったあとの表示。通らなかったなら、その理由と、送ったか。 */
export type Attempt =
  { fate: "done"; now: View; view: View } | { fate: Exclude<Fate, "done">; why: string; sent: boolean };

/**
 * 送る直前の状態を読み、押したときの文書のままかを確かめてから送る。読むのは {@link READ_WAIT_MS} まで待つ: 答えの返らない 1 つが、
 * うしろで待つものを止めたままにしない。`build` は、読んだ状態から依頼を作るか、送らない理由を言う。
 */
export async function attempt(
  { read, sendFile, failed, after }: Attempting,
  seen: View,
  build: (now: View) => DocumentRequest | string,
): Promise<Attempt> {
  const unsent = (why: string): Attempt => {
    failed(why);
    return { fate: "unsent", why, sent: false };
  };
  const answer = await within(after, READ_WAIT_MS, read());
  if (answer === null) return unsent("アプリから答えがありません。何も送っていません。もう 1 度実行してください");
  const { value: now } = answer;
  if (now === null) return unsent("アプリの状態を読めませんでした。もう 1 度実行してください");
  const request = build(now);
  if (typeof request === "string") return unsent(request);
  const why = objection(request, seen, now);
  if (why !== null) return unsent(why);
  const delivery = await sendFile(now, stated(request, seen, now), false);
  if (!delivery.sent) return { fate: "unsent", why: whyNot(delivery), sent: false };
  const { outcome } = delivery;
  if (outcome.ok) return { fate: "done", now, view: outcome.view };
  const fate = outcome.refusal.kind === "outcome_unknown" ? "unknown" : "refused";
  return { fate, why: whyNot(delivery), sent: true };
}
