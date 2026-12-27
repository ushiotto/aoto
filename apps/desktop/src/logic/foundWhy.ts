// 見つけた音を読めない・取り込めない理由を、狭い欄に出す言い方。種類の分かるものは画面の言葉で、することと一緒に言う。
import type { FailureKind } from "../types";
import type { Delivery } from "./outbox";
import { briefly, whyNot } from "./refusal";

export interface FoundWhy {
  /** 欄に出す文。 */
  text: string;
  /** ポインターを重ねると出る、すべて。 */
  full: string;
  /** 調べ直すか、取ってくるまで、この音は使えない (アプリは、取り込むことも断る)。 */
  lost: boolean;
}

const LOST: ReadonlySet<FailureKind> = new Set(["sound_gone", "sound_changed", "sound_not_downloaded"]);

/** 読む許可がないときの、OS の断りの番号 (macOS と Linux で同じ)。 */
const FORBIDDEN = /\(os error (?:1|13)\)/u;

/** `path` の音への頼みが、通らなかった理由。どの音のことかは欄に名前で出ているので、知らない理由からも、文のはじめの場所は省く。 */
export function foundWhy(delivery: Delivery, path: string): FoundWhy {
  if (!delivery.sent || delivery.outcome.ok) return { text: whyNot(delivery), full: whyNot(delivery), lost: false };
  const { refusal } = delivery.outcome;
  const { text, full } = briefly(refusal);
  const lost = LOST.has(refusal.kind);
  if (FORBIDDEN.test(refusal.message))
    return { text: "読む許可がありません。アクセス権を確かめてください", full, lost };
  return { text: text.startsWith(`${path}: `) ? text.slice(path.length + 2) : text, full, lost };
}
