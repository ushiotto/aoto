// 見つけた音を読めない・取り込めない理由を、狭い欄に出す言い方。種類の分かるものは画面の言葉で、することと一緒に言う。
import type { FailureKind } from "../types";
import type { Delivery } from "./outbox";
import { briefly, whyNot } from "./refusal";
import type { Refused } from "./refusals/command";

export interface FoundWhy {
  /** 欄に出す文。 */
  text: string;
  /** ポインターを重ねると出る、すべて。 */
  full: string;
  /** 調べ直すか、取ってくるまで、この音は使えない (アプリは、取り込むことも断る)。 */
  lost: boolean;
}

const LOST: ReadonlySet<FailureKind> = new Set(["sound_gone", "sound_changed", "sound_not_downloaded"]);

/** 読む許可がないときの、OS の断りの番号 (macOS と Linux で同じ)。文の終わりにある。 */
const FORBIDDEN = /\(os error (?:1|13)\)$/u;

/** `path` の音への頼みが、通らなかった理由。どの音のことかは欄に名前で出ているので、知らない理由からも、文のはじめの場所は省く。 */
export function foundWhy(delivery: Delivery, path: string): FoundWhy {
  if (!delivery.sent || delivery.outcome.ok) return { text: whyNot(delivery), full: whyNot(delivery), lost: false };
  return refusedWhy(delivery.outcome.refusal, path);
}

/** `path` の音が、`refusal` で断られた理由。 */
export function refusedWhy(refusal: Refused, path: string): FoundWhy {
  const { short, full } = briefly(refusal);
  const lost = LOST.has(refusal.kind);
  // 種類で分かるものは、文を読まない: 文には場所も入っていて、何とでも書いてありうる。
  if (short !== null) return { text: short, full, lost };
  const { message } = refusal;
  if (FORBIDDEN.test(message)) return { text: "読む許可がありません。アクセス権を確かめてください", full, lost };
  return { text: message.startsWith(`${path}: `) ? message.slice(path.length + 2) : message, full, lost };
}
