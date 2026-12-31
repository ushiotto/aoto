import { useCallback, useEffect, useEffectEvent, useRef, useState } from "react";
import type { Delivery } from "../logic/outbox";
import { objection, stated, type Stated } from "../logic/premiseFiles";
import { stopRequest } from "../logic/recording";
import { whyNot, whyNotStarted } from "../logic/refusal";
import type { AsideRequest, DocumentRequest } from "../logic/request";
import type { Slot } from "../logic/slots";
import { recordRequest, TAKE_LIST, takeRequest, type TakeAim } from "../logic/takes";
import type { QuantizeGrid, Recording, TakeList, View } from "../types";
import { usePerforming, type Performing } from "./usePerforming";

/** 録音とテイクの操作。どれも依頼 1 つ。`seen` は、押したときに見ていた表示。 */
export interface TakeActions {
  /** 演奏を曲に録ること。 */
  performing: Performing;
  /** スロット `at` に録音を始める。`quantize` は、弾いた音を寄せる格子。 */
  record: (seen: View, at: Slot, quantize?: QuantizeGrid) => void;
  /** 進んでいる録音 (入力の音か、弾いた音) を、次の境界で終える。 */
  stop: (recording: Pick<Recording, "take" | "document">) => void;
  /** テイクを、空のスロットに入れる・捨てる。 */
  perform: (seen: View, aim: TakeAim) => void;
  /** 一覧を開く・閉じる。開くときに読む。 */
  show: (open: boolean) => void;
  /** 読んだ一覧。まだ読めていなければ null。 */
  list: TakeList | null;
  /** 一覧での直前の操作が通らなかったか、一覧を読めなかった理由。 */
  problem: string | null;
  /** スロット `at` で、録音を始められなかった理由。ほかのスロットには出さない。 */
  unstarted: (seen: View, at: Slot) => string | null;
  /** 録音の結果を片づける。 */
  putAway: (take: string) => void;
}

interface Wiring {
  /** アプリのいまの状態を読む。 */
  read: () => Promise<View | null>;
  /** 文書の依頼を、ほかの操作と同じ列で送り、終わりまで待って、結果を下の帯に出す。 */
  sendFile: (current: View, request: Stated | null) => Promise<Delivery>;
  /** 文書の外の依頼を、同じ列で送り、仕事になったら終わりまで待って、結果を下の帯に出す。 */
  send: (build: () => AsideRequest) => Promise<Delivery>;
  notice: (event: { kind: "takes"; open: boolean } | { kind: "put_away"; take: string }) => void;
  /** 一覧を開いているか。 */
  open: boolean;
  /** 最後に終わった録音と、その行き先。替わったら、開いている一覧を読み直す。 */
  latest: string | null;
}

/** 録音を始める・終える操作と、テイクの一覧。`wiring` の関数は、作り直されないものであること (useCallback)。 */
export function useTakes({ read, sendFile, send, notice, open, latest }: Wiring): TakeActions {
  const [list, setList] = useState<TakeList | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [refused, setRefused] = useState<{ document: string; at: Slot; why: string } | null>(null);
  const tickets = useRef(0);

  /** 一覧を読む。答えは頼んだ順に届くとは限らないので、最後に始めた読みの答えだけを採る。返すのは、読めなかった理由。 */
  const relist = useCallback(async (): Promise<string | null> => {
    tickets.current += 1;
    const ticket = tickets.current;
    const delivery = await send(() => TAKE_LIST);
    if (ticket !== tickets.current) return null;
    const takes = delivery.sent && delivery.outcome.ok ? delivery.outcome.view.takes : undefined;
    if (takes === undefined) return `テイクの一覧を読めませんでした。${whyNot(delivery)}`;
    setList(takes);
    return null;
  }, [send]);

  /** 送る直前の状態を読み、押したときのものをまだ指しているかを確かめてから送る。返すのは、通らなかった理由。 */
  const attempt = useCallback(
    async (seen: View, build: (now: View) => DocumentRequest, explain = whyNot): Promise<string | null> => {
      const now = await read();
      if (now === null) return "アプリの状態を読めませんでした。もう 1 度実行してください";
      const request = build(now);
      const why = objection(request, seen, now);
      if (why !== null) return why;
      const delivery = await sendFile(now, stated(request, seen, now));
      return delivery.sent && delivery.outcome.ok ? null : explain(delivery);
    },
    [read, sendFile],
  );

  const record = useCallback(
    (seen: View, at: Slot, quantize?: QuantizeGrid) => {
      const begin = async () => {
        setRefused(null);
        const why = await attempt(seen, (now) => recordRequest(now, at, quantize), whyNotStarted);
        if (why !== null) setRefused({ document: seen.document, at, why });
      };
      void begin();
    },
    [attempt],
  );

  const unstarted = useCallback(
    ({ document }: View, { track, scene }: Slot) =>
      refused?.document === document && refused.at.track === track && refused.at.scene === scene ? refused.why : null,
    [refused],
  );

  const stop = useCallback(
    (recording: Pick<Recording, "take" | "document">) => {
      void send(() => stopRequest(recording));
    },
    [send],
  );

  const perform = useCallback(
    (seen: View, aim: TakeAim) => {
      const act = async () => {
        setProblem(null);
        const why = await attempt(seen, (now) => takeRequest(aim, now));
        // 通っても通らなくても、一覧は替わっているかもしれない。
        const unread = await relist();
        setProblem(why ?? unread);
      };
      void act();
    },
    [attempt, relist],
  );

  const show = useCallback(
    (shown: boolean) => {
      setProblem(null);
      if (shown) setList(null);
      notice({ kind: "takes", open: shown });
    },
    [notice],
  );

  // どの録音まで終わったあとの一覧を持っているか。
  const listedFor = useRef<string | null>(null);
  const refresh = useEffectEvent((ended: string | null) => {
    if (list !== null && listedFor.current === ended) return;
    listedFor.current = ended;
    const load = async () => {
      const unread = await relist();
      if (unread !== null) setProblem(unread);
    };
    void load();
  });
  useEffect(() => {
    if (open) refresh(latest);
  }, [open, latest]);

  const putAway = useCallback(
    (take: string) => {
      notice({ kind: "put_away", take });
    },
    [notice],
  );
  const performing = usePerforming({ send, notice });
  return { performing, record, unstarted, stop, perform, show, list, problem, putAway };
}
