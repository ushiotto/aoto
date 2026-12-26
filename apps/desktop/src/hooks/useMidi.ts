import { useCallback, useEffect, useRef, useState } from "react";
import { execute, onMidiChanged } from "../api";
import { MIDI_STATUS, midiSet, newerMidi, type MidiChoice } from "../logic/midi";
import type { Delivery } from "../logic/outbox";
import { refusalText } from "../logic/refusal";
import type { OutsideRequest } from "../logic/request";
import type { MidiStatus, View } from "../types";

/** 設定の依頼を、ほかの依頼と同じ列で送る。 */
export type SendAside = (build: (answered: View | null) => OutsideRequest | null) => Promise<Delivery>;

export interface Midi {
  /** まだ読めていなければ null。 */
  status: MidiStatus | null;
  /** 状態を読めなかった理由。 */
  error: string | null;
  /** 使う入力を変える。CLI の `aoto --live midi-set …` と同じ操作。 */
  set: (choice: MidiChoice) => void;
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

  const set = useCallback(
    (choice: MidiChoice) => {
      const perform = async () => {
        // 前の依頼の答えは、この部品に届くより先に、列が次の依頼を作るときに渡してくる。
        const delivery = await send((answered) => {
          const latest = newerMidi(newest.current, answered?.audio?.midi);
          return latest === null ? null : midiSet(choice(latest));
        });
        if (delivery.sent && delivery.outcome.ok) hear(delivery.outcome.view.audio?.midi);
      };
      void perform();
    },
    [send, hear],
  );

  return { status, error, set };
}
