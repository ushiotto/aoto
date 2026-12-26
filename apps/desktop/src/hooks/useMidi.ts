import { useCallback, useEffect, useRef, useState } from "react";
import { execute, onMidiChanged } from "../api";
import type { ScreenTarget } from "../logic/mapTargets";
import { MIDI_STATUS, midiLearn, midiSet, newerMidi, type MidiChoice } from "../logic/midi";
import type { Delivery } from "../logic/outbox";
import { refusalText } from "../logic/refusal";
import type { AsideRequest } from "../logic/request";
import type { DocumentId, MidiStatus, View } from "../types";

/** 設定の依頼を、ほかの依頼と同じ列で送る。 */
export type SendAside = (build: (answered: View | null) => AsideRequest | null) => Promise<Delivery>;

export interface Midi {
  /** まだ読めていなければ null。 */
  status: MidiStatus | null;
  /** 状態を読めなかった理由。 */
  error: string | null;
  /** 使う入力を変える。CLI の `aoto --live midi-set …` と同じ操作。 */
  set: (choice: MidiChoice) => void;
  /** 次に動いたつまみを `target` に割り当てる。`document` は、選んだときの文書。 */
  learn: (target: ScreenTarget, document: DocumentId) => void;
  /**
   * 待つのをやめる (待っていなければ、何も送らない)。`own` なら、この画面が最後に頼んだ待ちだけ、`shown` なら、いま画面に出ている
   * 待ち (CLI が始めたものでも)。どちらも、そのあとでほかの誰かが待ち始めたものは、止めない。
   */
  stopLearning: (whose: "own" | "shown", document: DocumentId) => void;
}

/**
 * MIDI の入力の状態。設定の欄が出ているあいだだけ、知らせを受け取る: 鍵盤を弾くたびに届く (1 秒に 10 回まで) ので、
 * 画面全体の状態には入れず、描き直すのは、これを使う部品だけにする。
 */
export function useMidi(send: SendAside): Midi {
  const [status, setStatus] = useState<MidiStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  // 列で待っている設定の依頼は、送るときに、いちばん新しい状態から作る。
  const newest = useRef<MidiStatus | null>(null);
  /** この画面が最後に頼んだ待ちの番号。答えが来るまで、分からない。頼んでいないか、断られたら null。 */
  const asked = useRef<Promise<number | null>>(Promise.resolve(null));

  const hear = useCallback((heard: MidiStatus | undefined) => {
    newest.current = newerMidi(newest.current, heard);
    setStatus(newest.current);
  }, []);

  useEffect(() => {
    let unmounted = false;
    let stop = () => {};
    const start = async () => {
      // 購読が成り立ってから読む (先に読むと、そのあいだの変化が届かない)。購読できなくても、いまの状態は読む。
      stop = await onMidiChanged(hear).catch(() => stop);
      if (unmounted) {
        stop();
        return;
      }
      const outcome = await execute(MIDI_STATUS);
      if (outcome.ok) hear(outcome.view.audio?.midi);
      else setError(refusalText(outcome.refusal));
    };
    void start();
    return () => {
      unmounted = true;
      stop();
    };
  }, [hear]);

  /** 送る直前の状態から作った依頼を送る。 */
  const request = useCallback(
    (build: (latest: MidiStatus) => AsideRequest | null): Promise<MidiStatus | null> => {
      const perform = async () => {
        // 前の依頼の答えは、この部品に届くより先に、列が次の依頼を作るときに渡してくる。
        const delivery = await send((answered) => {
          const latest = newerMidi(newest.current, answered?.audio?.midi);
          return latest === null ? null : build(latest);
        });
        if (!delivery.sent || !delivery.outcome.ok) return null;
        const answer = delivery.outcome.view.audio?.midi;
        hear(answer);
        return answer ?? null;
      };
      return perform();
    },
    [send, hear],
  );

  const set = useCallback(
    (choice: MidiChoice) => {
      void request((latest) => midiSet(choice(latest)));
    },
    [request],
  );
  const learn = useCallback(
    (target: ScreenTarget, document: DocumentId) => {
      const answer = request(() => midiLearn(target, document));
      asked.current = answer.then((heard) => heard?.learns ?? null);
    },
    [request],
  );
  const stopLearning = useCallback(
    (whose: "own" | "shown", document: DocumentId) => {
      const stop = async () => {
        const only = whose === "own" ? await asked.current : newest.current?.learns;
        if (typeof only !== "number") return;
        await request((latest) =>
          latest.learning === null || latest.learns !== only ? null : midiLearn(null, document, only),
        );
      };
      void stop();
    },
    [request],
  );

  return { status, error, set, learn, stopLearning };
}
