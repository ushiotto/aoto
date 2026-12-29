import { useCallback, useState } from "react";
import {
  bounceOrder,
  bounceRequest,
  bounceUnready,
  firstBounce,
  rechosen,
  type BounceChoices,
  type BounceRate,
} from "../logic/bounceOrder";
import { endOf, placeOf, type BounceEnd } from "../logic/bounceReport";
import { launched } from "../logic/launching";
import { whyNot } from "../logic/refusal";
import type { BounceNotice, SessionState } from "../logic/session";
import type { Job, Track, View } from "../types";
import type { DocumentSession } from "./useDocumentSession";
import { useShown } from "./useShown";

/** トラックのバウンスの操作。注文 1 つが、依頼 1 つ (`aoto --live bounce`)。 */
export interface BounceActions {
  /** 選んだこと。開いていなければ null。 */
  choices: BounceChoices | null;
  choose: (change: Partial<BounceChoices>) => void;
  /** `track` のダイアログを開く。 */
  ask: (track: Track, seen: View) => void;
  close: () => void;
  /** 選んだとおりに始める。アプリが始めたら、ダイアログを閉じる。始められなければ、理由を出す。 */
  start: (track: Track, seen: View) => void;
  /** 進んでいる仕事 (画面が始めたものとは限らない)。あいだは、始められない。 */
  job: Job | null;
  /** 始められなかった理由。 */
  problem: string | null;
  /** 終わったバウンスの知らせ。片づけたら null。 */
  end: BounceEnd | null;
  /** できたものを選び、見えるところへ出して、フォーカスを置く。 */
  show: (seen: View) => void;
  putAway: () => void;
}

interface Wiring extends Pick<DocumentSession, "read" | "sendFile"> {
  notice: (event: BounceNotice) => void;
  session: Pick<DocumentSession, "select" | "showSong"> & Pick<SessionState, "song" | "selected" | "job">;
}

/** トラックのバウンス。`read`・`sendFile`・`notice` は、作り直されないものであること (useCallback)。 */
export function useBounce({ read, sendFile, notice, session }: Wiring): BounceActions {
  const { song, selected, job } = session;
  const [choices, setChoices] = useState<BounceChoices | null>(null);
  const [rate, setRate] = useState<BounceRate>("output");
  const [problem, setProblem] = useState<string | null>(null);
  const [isAsking, setAsking] = useState(false);
  const [end, setEnd] = useState<BounceEnd | null>(null);
  const reveal = useShown(session);

  const close = useCallback(() => {
    notice({ kind: "bounce", track: null });
  }, [notice]);
  const ask = (track: Track, seen: View) => {
    setProblem(null);
    setChoices(firstBounce(track, seen, { song, selected, rate }));
    notice({ kind: "bounce", track: track.id });
  };
  const choose = (change: Partial<BounceChoices>) => {
    setProblem(null);
    if (change.rate !== undefined) setRate(change.rate);
    setChoices((now) => now && rechosen(now, change));
  };
  const launch = async (track: Track, seen: View, chosen: BounceChoices) => {
    const order = bounceOrder(track.id, chosen);
    const now = await read();
    if (order === null) return;
    if (now === null) {
      setProblem("アプリの状態を読めませんでした。もう 1 度実行してください");
      return;
    }
    await launched((begun) => sendFile(now, bounceRequest(order, seen, now), true, begun), {
      begun: () => {
        setEnd(null);
        close();
      },
      refused: (delivery) => {
        setProblem(whyNot(delivery));
      },
      ended: (delivery) => {
        setEnd(endOf(track.name, seen.document, delivery));
      },
    });
  };
  const start = (track: Track, seen: View) => {
    // 答えを待つあいだは、もう 1 度押しても始めない。
    if (choices === null || isAsking || bounceUnready(choices, track, job) !== null) return;
    setAsking(true);
    setProblem(null);
    launch(track, seen, choices)
      .catch((error: unknown) => {
        setProblem(String(error));
      })
      .finally(() => {
        setAsking(false);
      });
  };
  const show = (seen: View) => {
    const at = end && placeOf(end, seen);
    if (at !== null) reveal(at);
  };
  const putAway = () => {
    setEnd(null);
  };
  return { choices, choose, ask, close, start, job, problem, end, show, putAway };
}
