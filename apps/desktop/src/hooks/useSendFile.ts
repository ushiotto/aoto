import { useCallback, useState } from "react";
import type { Editor } from "../logic/editor";
import { createJobs, type JobDeps, type Jobs } from "../logic/jobs";
import { createLine, joined, type Line } from "../logic/line";
import type { Delivery, Outbox } from "../logic/outbox";
import type { Stated } from "../logic/premiseFiles";
import type { AsideRequest } from "../logic/request";
import type { JobId, View } from "../types";

interface Wiring extends JobDeps {
  outbox: Pick<Outbox, "send" | "aside" | "pending" | "idle">;
  editor: Pick<Editor, "endGesture" | "answered" | "heard">;
  /** 結果を下の帯に出す。 */
  show: (delivery: Delivery, quiet?: boolean) => void;
}

export interface SendFile {
  /** 前の操作が終わってから、何を送るかを決める操作の列 (プリセット)。 */
  line: Line;
  /** 依頼の列と操作の列を合わせたもの: 窓を閉じる前に、数えて待つ。 */
  pressed: Pick<Outbox, "pending" | "idle">;
  /** `ms` ミリ秒たったら呼ぶ (画面が消えたら、やめる)。 */
  after: JobDeps["after"];
  /** `counted` が偽なら、窓を閉じる前に待つ数に入れない (頼んだ操作のほうで数えている)。仕事になったら、その名前を `begun` に渡す。 */
  sendFile: (
    confirmed: View,
    request: Stated | null,
    counted?: boolean,
    begun?: (job: JobId) => void,
  ) => Promise<Delivery>;
  /** 文書の外の依頼を、同じ列で送り、仕事になったら終わりまで待つ。`quiet` なら、結果を下の帯に出さない。 */
  aside: (
    build: (answered: View | null) => AsideRequest | null,
    quiet?: boolean,
    begun?: (job: JobId) => void,
  ) => Promise<Delivery>;
  /** 画面が始めた仕事が終わった、という知らせを渡すところ。 */
  jobEnded: Jobs["ended"];
}

/**
 * 文書の依頼 (新規・開く・保存・終える、前の起動の作業を取り戻す・捨てる) を、ほかの操作と同じ列で送り、結果を下の帯に出す。前提は、確かめたときに
 * 見ていた表示だけ。受け取るのは、何を当てにしているかを確かめた依頼だけ (src/logic/premiseFiles.ts)。確かめて崩れていたら (null)、何も送らない。
 *
 * 音声ファイルを写す保存・取り戻しは、アプリの仕事になる。そのときは、列の外で終わりを待つ (列はもう空いていて、ほかの操作は進む)。
 */
export function useSendFile({ execute, after, outbox, editor, show }: Wiring): SendFile {
  const [line] = useState(createLine);
  const [pressed] = useState(() => joined(outbox, line));
  const [jobs] = useState(() => createJobs({ execute, after }));
  const sendFile = useCallback(
    async (
      confirmed: View,
      request: Stated | null,
      counted = true,
      begun?: (job: JobId) => void,
    ): Promise<Delivery> => {
      // 保存・開く・新規を頼んだら、続いていたジェスチャーは終わり (答えを待たない)。終えないと、保存の直後に同じつまみを
      // 動かしたとき、保存した状態が、まとめた段の途中に埋もれる (Undo で保存した状態に戻れなくなる)。
      // アプリも、保存が通ったらジェスチャーを切る (CLI の保存でも同じ)。
      editor.endGesture();
      if (request === null) return { sent: false };
      const answered = await outbox.send(confirmed, () => request, true, counted);
      editor.answered(answered);
      const delivery = await jobs.settled(answered, begun);
      if (delivery !== answered && delivery.sent && delivery.outcome.ok) editor.heard(delivery.outcome.view);
      show(delivery);
      return delivery;
    },
    [outbox, jobs, editor, show],
  );
  const aside = useCallback<SendFile["aside"]>(
    async (build, quiet = false, begun) => {
      const delivery = await jobs.settled(await outbox.aside(build, quiet), begun);
      // 文書の外の依頼の答えが運んでくる表示には、ほかの誰かの変更も入っている。
      // 追い越して送ったものの表示には、答えを待っている自分の編集も入りうる: ほかの誰かの変更として、掴んでいるつまみを放さない。
      if (delivery.sent && delivery.hurried) editor.answered(delivery);
      else if (delivery.sent && delivery.outcome.ok) editor.heard(delivery.outcome.view);
      show(delivery, quiet);
      return delivery;
    },
    [outbox, jobs, editor, show],
  );
  return { sendFile, aside, line, pressed, after, jobEnded: jobs.ended };
}
