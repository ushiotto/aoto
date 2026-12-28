import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { execute, onMidiChanged } from "../api";
import type { ScreenTarget } from "../logic/mapTargets";
import {
  createMidiSeen,
  MIDI_STATUS,
  midiLearn,
  midiSet,
  newerMidi,
  type MidiChoice,
  type MidiSeen,
} from "../logic/midi";
import type { Delivery } from "../logic/outbox";
import { refusalText } from "../logic/refusal";
import type { AsideRequest } from "../logic/request";
import type { DocumentId, MidiStatus, View } from "../types";
import { PRESSES, usePresses } from "./usePresses";

/** 設定の依頼を、ほかの依頼と同じ列で送る。`quiet` は、画面がひとりでに送るもの (`DocumentSession.send`)。 */
export type SendAside = (build: (answered: View | null) => AsideRequest | null, quiet?: boolean) => Promise<Delivery>;

/** MIDI の入力の操作と、状態の置き場。 */
export interface Midi {
  seen: MidiSeen;
  /** 状態を読み直す。 */
  read: () => void;
  /** 使う入力を変える。CLI の `aoto --live midi-set …` と同じ操作。 */
  set: (choice: MidiChoice) => void;
  /** 次に動いたつまみを `target` に割り当てる。`document` は、選んだときの文書。 */
  learn: (target: ScreenTarget, document: DocumentId) => void;
  /**
   * 待つのをやめる (待っていなければ、何も送らない)。`own` なら、この画面が最後に頼んだ待ちだけ、`any` なら、いま待っているもの
   * (CLI が始めたものでも)。どちらも、そのあとでほかの誰かが待ち始めたものは、止めない。答えが届いたら (断られても) 終わる。
   */
  stopLearning: (whose: "own" | "any", document: DocumentId) => Promise<void>;
}

/**
 * MIDI の入力の状態。画面に 1 つ。割り当てを待っているかは、どの欄も開いていなくても要る (CLI も始める。src/logic/pressOwner.ts) ので、
 * いつも知らせを受け取る。鍵盤を弾くたびに届く (1 秒に 10 回まで) ので、画面全体の状態には入れず、描き直すのは、状態を見せる
 * 欄 ({@link useMidiStatus}) だけにする。
 */
export function useMidi(send: SendAside, view: View | null): Midi {
  const [seen] = useState(createMidiSeen);
  /** この画面が最後に頼んだ待ちの番号。答えが来るまで、分からない。頼んでいないか、断られたら null。 */
  const asked = useRef<Promise<number | null>>(Promise.resolve(null));

  const hear = useCallback(
    (heard: MidiStatus | undefined) => {
      seen.hear(heard);
      const status = seen.now().status;
      if (status !== null) PRESSES.waiting(status.learning === null ? null : status.learns);
    },
    [seen],
  );
  const read = useCallback(() => {
    const perform = async () => {
      const outcome = await execute(MIDI_STATUS);
      if (outcome.ok) hear(outcome.view.audio?.midi);
      else seen.fail(refusalText(outcome.refusal));
    };
    void perform();
  }, [hear, seen]);

  useEffect(() => {
    let unmounted = false;
    let stop = () => {};
    const start = async () => {
      // 購読が成り立ってから読む (先に読むと、そのあいだの変化が届かない)。購読できなくても、いまの状態は読む。
      stop = await onMidiChanged(hear).catch(() => stop);
      if (unmounted) stop();
      else read();
    };
    void start();
    return () => {
      unmounted = true;
      stop();
    };
  }, [hear, read]);

  /** 送る直前の状態から作った依頼を送る。 */
  const request = useCallback(
    async (build: (latest: MidiStatus) => AsideRequest | null): Promise<MidiStatus | null> => {
      // 前の依頼の答えは、この部品に届くより先に、列が次の依頼を作るときに渡してくる。
      const delivery = await send((answered) => {
        const latest = newerMidi(seen.now().status, answered?.audio?.midi);
        return latest === null ? null : build(latest);
      });
      if (!delivery.sent || !delivery.outcome.ok) return null;
      const answer = delivery.outcome.view.audio?.midi;
      // 答えと一緒に来た状態は、頼んだ側が続きを始めるより先に伝える (知らせは、もっとあとに届くこともある)。
      hear(answer);
      return answer ?? null;
    },
    [send, hear, seen],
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
    async (whose: "own" | "any", document: DocumentId) => {
      const shown = whose === "any" ? (seen.now().status?.learns ?? 0) : 0;
      const only = Math.max(shown, (await asked.current) ?? 0);
      await request((latest) =>
        latest.learning === null || latest.learns !== only ? null : midiLearn(null, document, only),
      );
    },
    [request, seen],
  );

  usePresses(view, { learn, stopLearning });
  return { seen, read, set, learn, stopLearning };
}

/** 状態と、読めなかった理由。欄を出したときに、読み直す。 */
export function useMidiStatus({ seen, read }: Midi) {
  useEffect(() => {
    read();
  }, [read]);
  return useSyncExternalStore(seen.subscribe, seen.now);
}
