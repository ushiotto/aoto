import { useCallback, useMemo } from "react";
import { cancelJobRequest } from "../logic/jobs";
import { whyNot } from "../logic/refusal";
import type { Asked } from "../logic/tableAsking";
import { askTable, cutTable, type CutChoices } from "../logic/tableCut";
import { pickAudioFile } from "../api";
import type { JobId, Track, View } from "../types";
import type { DocumentSession } from "./useDocumentSession";

/** 音から表を切る操作。どれも依頼 1 つ (`aoto --live table-cut`)。 */
export interface TableCuts {
  /** 切るところを尋ねる。何も変えず、下の帯の行も変えない。 */
  ask: (seen: View, track: Track, choices: CutChoices, begun: (job: JobId) => void) => Promise<Asked>;
  /** 尋ねているのをやめる。 */
  stop: (job: JobId) => void;
  /** 選んだとおりに切って、鳴らす。返すのは、切れなかったわけ。 */
  cut: (seen: View, track: Track, choices: CutChoices) => Promise<string | null>;
  /** 切る WAV を選んでもらう。やめたら null。 */
  pick: () => Promise<string | null>;
}

/** `read`・`send`・`sendFile` は、作り直されないものであること (useCallback)。 */
export function useTableCuts({ read, send, sendFile }: Pick<DocumentSession, "read" | "send" | "sendFile">): TableCuts {
  const ask = useCallback<TableCuts["ask"]>(
    async (seen, track, choices, begun) => {
      const delivery = await send(() => askTable(seen, track, choices), true, begun);
      if (!delivery.sent) return { why: whyNot(delivery) };
      const { outcome } = delivery;
      if (!outcome.ok) {
        if (outcome.refusal.kind === "job_running") return "busy";
        return outcome.refusal.kind === "cancelled" ? "stopped" : { why: whyNot(delivery) };
      }
      const { table_cut: report } = outcome.view;
      return report === undefined ? { why: "切るところを、読めませんでした" } : { report };
    },
    [send],
  );
  const stop = useCallback(
    (job: JobId) => {
      void send(() => cancelJobRequest(job), true);
    },
    [send],
  );
  const cut = useCallback<TableCuts["cut"]>(
    async (seen, track, choices) => {
      const now = await read();
      if (now === null) return "アプリの状態を読めませんでした。もう 1 度実行してください";
      const delivery = await sendFile(now, cutTable(track, choices, seen, now));
      return delivery.sent && delivery.outcome.ok ? null : whyNot(delivery);
    },
    [read, sendFile],
  );
  return useMemo(() => ({ ask, stop, cut, pick: pickAudioFile }), [ask, stop, cut]);
}
