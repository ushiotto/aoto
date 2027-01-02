// 依頼の列 (src/logic/outbox.ts) が外に頼むことと、その待ち方。React にも Tauri にも時計にも依存しない。
import type { ClipId, Request, View } from "../types";
import type { LinePlace } from "./lineContent";
import type { Outcome } from "./refusal";

/** 答えを待ちはじめてから、下の帯に「応答待ち」と出すまで (ミリ秒)。 */
export const WAITING_NOTICE_MS = 400;
/** 答えを待つのをやめるまで (ミリ秒)。やめた依頼は、実行されたか分からないものとして扱う。 */
export const ANSWER_TIMEOUT_MS = 10_000;

/** 列が外に頼むこと。 */
export interface Courier {
  /** 依頼をアプリに送る。 */
  execute: (request: Request) => Promise<Outcome>;
  /** 前提にする表示に、クリップの中身を足す (src/logic/openClip.ts)。読めなければ null。 */
  withClip: (base: View, clip: ClipId) => Promise<View | null>;
  /** 前提にする表示に、曲の時間の線の点を足す (src/logic/openLine.ts)。読めなければ null。 */
  withLine: (base: View, place: LinePlace) => Promise<View | null>;
  /** 前提にする表示に、無いトラックの並びを足す (src/logic/heldLists.ts)。読めなければ null。 */
  withLists: (base: View) => Promise<View | null>;
  /** `ms` ミリ秒たったら `run` を呼ぶ。戻り値を呼ぶと、やめる。 */
  after: (ms: number, run: () => void) => () => void;
  /** 送った依頼の答えが、{@link WAITING_NOTICE_MS} たっても返らない。 */
  waiting: (request: Request) => void;
}

const unknown = (message: string): Outcome => ({ ok: false, refusal: { kind: "outcome_unknown", message } });

/** 依頼を送って、答えを待つ。待ちすぎたら、待つのをやめる。 */
export const attempt = (courier: Courier, request: Request, quiet = false): Promise<Outcome> =>
  new Promise((resolve) => {
    const timers: (() => void)[] = [];
    const finish = (outcome: Outcome) => {
      for (const cancel of timers.splice(0)) cancel();
      resolve(outcome);
    };
    timers.push(
      courier.after(WAITING_NOTICE_MS, () => {
        if (!quiet) courier.waiting(request);
      }),
      courier.after(ANSWER_TIMEOUT_MS, () => {
        finish(unknown(`no answer within ${ANSWER_TIMEOUT_MS / 1000} s`));
      }),
    );
    courier.execute(request).then(finish, (error: unknown) => {
      finish(unknown(error instanceof Error ? error.message : String(error)));
    });
  });

/** 元にする表示に中身を足す `read` を待つ。読めないか、待ちすぎたら null (列を止めない)。 */
export async function filled(courier: Pick<Courier, "after">, read: () => Promise<View | null>): Promise<View | null> {
  const timers: (() => void)[] = [];
  const late = new Promise<null>((resolve) => {
    timers.push(
      courier.after(ANSWER_TIMEOUT_MS, () => {
        resolve(null);
      }),
    );
  });
  const view = await Promise.race([read().catch(() => null), late]);
  for (const cancel of timers) cancel();
  return view;
}
