import { useCallback, useMemo } from "react";
import { cancelJobRequest } from "../logic/jobs";
import { whyNot } from "../logic/refusal";
import type { Asked } from "../logic/tableAsking";
import { askTable, cutTable, type CutChoices } from "../logic/tableCut";
import { pickAudioFile } from "../api";
import type { FailureKind, JobId, TableCutReport, Track, View } from "../types";
import type { DocumentSession } from "./useDocumentSession";

/** 切れなかったわけ。`reread` なら、音のファイルが、見せている答えのときのものではない。 */
export interface Uncut {
  why: string;
  reread: boolean;
}

const UNREAD = "アプリの状態を読めませんでした。もう 1 度実行してください";
const CHANGED = "音のファイルが書き換えられていたので、切りませんでした。切るところを調べ直しました";
const GONE: ReadonlySet<FailureKind> = new Set(["sound_gone", "sound_not_downloaded"]);

/** 音から表を切る操作。どれも依頼 1 つ (`aoto --live table-cut`)。 */
export interface TableCuts {
  /** 切るところを尋ねる。何も変えず、下の帯の行も変えない。 */
  ask: (seen: View, track: Track, choices: CutChoices, begun: (job: JobId) => void) => Promise<Asked>;
  /** 尋ねているのをやめる。 */
  stop: (job: JobId) => void;
  /** 見せている答え `report` のとおりに切って、鳴らす。返すのは、切れなかったわけ。 */
  cut: (seen: View, track: Track, choices: CutChoices, report: TableCutReport) => Promise<Uncut | null>;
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
        const { kind } = outcome.refusal;
        if (kind === "job_running" || kind === "replaced") return "busy";
        return kind === "cancelled" ? "stopped" : { why: whyNot(delivery) };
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
    async (seen, track, choices, report) => {
      const now = await read();
      if (now === null) return { why: UNREAD, reread: false };
      const delivery = await sendFile(now, cutTable(track, choices, report, seen, now));
      if (!delivery.sent) return { why: whyNot(delivery), reread: false };
      const { outcome } = delivery;
      if (outcome.ok) return null;
      if (outcome.refusal.kind === "sound_changed") return { why: CHANGED, reread: true };
      return { why: whyNot(delivery), reread: GONE.has(outcome.refusal.kind) };
    },
    [read, sendFile],
  );
  return useMemo(() => ({ ask, stop, cut, pick: pickAudioFile }), [ask, stop, cut]);
}
