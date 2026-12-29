// 長い仕事になる依頼を送り、「始まった」「始められなかった」「終わった」を 1 度ずつ知らせる。書き出しとバウンスの、ダイアログの裏側。
import type { Delivery } from "./outbox";

interface Told {
  /** 始まった (仕事にならずに通ったときも)。 */
  begun: () => void;
  /** 始められなかった。 */
  refused: (delivery: Delivery) => void;
  /** 始まったものが、終わった。 */
  ended: (delivery: Delivery) => void;
}

/** `send` は、仕事になったら渡した関数を呼び、終わりまで待つ。返すのは、始まるか、断られるまで。送れなければ、失敗する。 */
export const launched = (send: (begun: () => void) => Promise<Delivery>, told: Told): Promise<void> =>
  new Promise<void>((settled, failed) => {
    let isBegun = false;
    const begin = () => {
      isBegun = true;
      told.begun();
      settled();
    };
    const finish = (delivery: Delivery) => {
      if (!isBegun && delivery.sent && delivery.outcome.ok) begin();
      if (isBegun) told.ended(delivery);
      else told.refused(delivery);
      settled();
    };
    send(begin).then(finish).catch(failed);
  });
