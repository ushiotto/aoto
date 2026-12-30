// 切れ目の線から次までを、そのまま聞くこと。鳴らすのはアプリの試し聞きで、ここは、頼みの組み立てと、状態の言い方だけ。DOM に依存しない。
import type { AudioStatus, Preview, PreviewSound } from "../types";
import type { Delivery } from "./outbox";
import { SOUND_STOP, TWICE_MS } from "./preview";
import { refusalText, whyNot } from "./refusal";
import type { OutsideRequest } from "./request";

/** この欄から、最後に聞くと頼んだところ。 */
export interface AskedPart {
  /** 音の中身の指紋。アプリの置き場では、ファイルの名前に入っている。 */
  sha256: string;
  start: number;
  over: boolean;
  /** 頼んだときの、最後の試し聞きの番号。これより前のものは、この頼みの答えではない。 */
  after: number;
  /** 頼んだ時刻 (ミリ秒)。 */
  at: number;
  /** 断られたなら、そのわけ。 */
  why: string | null;
}

/** 最後の試し聞きが、`asked` のものなら、それ。 */
const heardBy = ({ sound }: Preview, asked: Pick<AskedPart, "sha256" | "after">): PreviewSound | null =>
  sound !== null && sound.turn > asked.after && sound.path.includes(asked.sha256) ? sound : null;

const isTooLoud = (preview: Preview, asked: AskedPart | null): boolean =>
  asked !== null && heardBy(preview, asked)?.state === "too_loud";

/**
 * `start` から聞くと頼む。0 dB を超えて止まったところを、もう 1 度頼んだら、そのまま鳴らす: 続けて 2 度押しただけのもの
 * ({@link TWICE_MS}) は、そうとみなさない。
 */
export const askedPart = (
  preview: Preview,
  { sha256, start }: Pick<AskedPart, "sha256" | "start">,
  last: AskedPart | null,
  at: number,
): AskedPart => ({
  sha256,
  start,
  over:
    last?.sha256 === sha256 &&
    last.start === start &&
    (last.over || (isTooLoud(preview, last) && at - last.at >= TWICE_MS)),
  after: preview.sound?.turn ?? 0,
  at,
  why: null,
});

/** 欄から離れるときに送るもの。この欄の頼んだ音が鳴っていなければ null: ほかの試し聞きは止めない。 */
export function leavingPart({ preview }: AudioStatus, asked: AskedPart): OutsideRequest | null {
  const state = heardBy(preview, asked)?.state;
  return state === "reading" || state === "playing" ? SOUND_STOP : null;
}

/** 断られたわけ。通っていれば null。 */
export const refusedPart = (delivery: Delivery): string | null =>
  delivery.sent && delivery.outcome.ok ? null : whyNot(delivery);

/** 鳴らせなかった・止まったわけと、すること。無ければ null。 */
export function partSaid(preview: Preview | null, asked: AskedPart | null): string | null {
  if (preview === null || asked === null) return null;
  if (asked.why !== null) return asked.why;
  const heard = heardBy(preview, asked);
  if (heard?.state === "failed") return refusalText(heard.refusal);
  return heard?.state === "too_loud" ? "0 dB を超えるので止めました。もう 1 度押すと、このまま鳴らします" : null;
}
