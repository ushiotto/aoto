// 見つけた音を読めない・取り込めない理由を、狭い欄に出す言い方。種類の分かるものは画面の言葉で、することと一緒に言う。
import type { FailureKind } from "../types";
import type { Delivery } from "./outbox";
import { briefly, whyNot } from "./refusal";
import { diskText } from "./refusals/appFile";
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

/** 音への頼みが、通らなかった理由。 */
export function foundWhy(delivery: Delivery): FoundWhy {
  if (!delivery.sent || delivery.outcome.ok) return { text: whyNot(delivery), full: whyNot(delivery), lost: false };
  return refusedWhy(delivery.outcome.refusal);
}

/** 音が、`refusal` で断られた理由。どの音のことかは欄に名前で出ているので、ディスクの断りでは、名前を省く。 */
export function refusedWhy(refusal: Refused): FoundWhy {
  const { short, full } = briefly(refusal);
  const { app } = refusal;
  const text = app?.name === "disk" ? diskText(app.of.why) : (short ?? full);
  return { text, full, lost: LOST.has(refusal.kind) };
}
