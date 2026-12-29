import { useCallback } from "react";
import { dropRequest, layRequest, performRequest, resultName } from "../logic/performing";
import type { Delivery } from "../logic/report";
import { undoPerformance, type PerformRequest, type UndoPerformanceRequest } from "../logic/request";
import type { SongRecorded, SongRecording, View } from "../types";

/** 演奏を曲に録る操作。 */
export interface Performing {
  /** 録り始める。曲が止まっていれば、動き出すのを待つ。 */
  start: (view: View) => void;
  /** 終えて、曲に並べる。まだ動き出していなければ、何も並べずにやめる。 */
  stop: (view: View, live: SongRecording) => void;
  /** 捨てる。曲は変わらない。 */
  drop: (view: View, live: SongRecording) => void;
  /** 並べた演奏を取り消す。通ったら、結果も片づける。並べたあとの編集があれば、断られて、何も変わらない。 */
  undo: (result: SongRecorded) => void;
  /** 読んだ結果を片づける。 */
  putAway: (result: SongRecorded) => void;
}

interface Wiring {
  /** 文書の外の依頼を、ほかの操作と同じ列で送る。 */
  send: (build: () => PerformRequest | UndoPerformanceRequest) => Promise<Delivery>;
  notice: (event: { kind: "put_away"; take: string }) => void;
}

export function usePerforming({ send, notice }: Wiring): Performing {
  const start = useCallback(
    (view: View) => {
      void send(() => performRequest(view));
    },
    [send],
  );
  const stop = useCallback(
    (view: View, live: SongRecording) => {
      void send(() => layRequest(view, live));
    },
    [send],
  );
  const drop = useCallback(
    (view: View, live: SongRecording) => {
      void send(() => dropRequest(view, live));
    },
    [send],
  );
  const putAway = useCallback(
    (result: SongRecorded) => {
      notice({ kind: "put_away", take: resultName(result) });
    },
    [notice],
  );
  const undo = useCallback(
    (result: SongRecorded) => {
      const act = async () => {
        const delivery = await send(() => undoPerformance(result));
        if (delivery.sent && delivery.outcome.ok) putAway(result);
      };
      void act();
    },
    [send, putAway],
  );
  return { start, stop, drop, undo, putAway };
}
