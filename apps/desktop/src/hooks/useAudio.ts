import { useCallback, useRef } from "react";
import { execute } from "../api";
import { told, type Ends } from "../logic/action";
import {
  AUDIO_DEVICES,
  AUDIO_RESTART,
  AUDIO_STATUS,
  audioSet,
  lastEventSerial,
  listingOf,
  newsSince,
  seeStatus,
  type AudioChoice,
  type AudioSeen,
} from "../logic/audio";
import { refusalText } from "../logic/refusal";
import type { AudioNotice } from "../logic/session";
import type { OutsideRequest } from "../logic/request";
import type { AudioStatus, View } from "../types";
import { useAudioSync } from "./useAudioSync";
import type { SendAside } from "./useMidi";

export interface Audio {
  /** 音声の設定を変える。CLI の `aoto --live audio-set …` と同じ操作。変更は、送る直前の設定から作る。 */
  set: (choice: AudioChoice, ends?: Ends) => void;
  /** 音声の流れを開き直す。CLI の `aoto --live audio-restart` と同じ操作。 */
  restart: () => void;
  /** 音声の設定の欄を開く・閉じる。開くときに、デバイスの一覧を読む。 */
  show: (open: boolean) => void;
  /** 設定の依頼を送る列。MIDI の入力の設定 (src/hooks/useMidi.ts) も、ここに並ぶ。 */
  send: SendAside;
}

/** 画面全体の状態 (src/hooks/useSession.ts) とのつなぎ。 */
interface Wiring {
  /** 設定の依頼を、ほかの依頼と同じ列で送る。依頼は、送る直前に、前の設定の依頼の答えを受け取って作る。 */
  send: SendAside;
  /** 音声について起きたことを、画面の状態に伝える。 */
  notice: (event: AudioNotice) => void;
  /** 設定の欄を開いているか。 */
  preferences: boolean;
  audio: AudioSeen;
}

/**
 * 音声の状態を読み、知らせを受け取り、設定の操作を送る。状態そのもの (音声の状態、デバイスの一覧、欄を開いているか) は
 * 画面全体の状態 (src/logic/session.ts) にあり、文書が替わっても変わらない。ここが覚えるのは、一覧の読みの番号と、
 * どの出来事までを見て一覧を読んだか、だけ。
 * 設定と開き直しは、`send` で、ほかの依頼と同じ列に入れて送る (結果は下の帯に出る)。
 */
export function useAudio({ send, notice, preferences, audio }: Wiring): Audio {
  // 一覧の読みを始めるたびに 1 つ進める番号。答えは頼んだ順に届くとは限らないので、あとに始めた読みの答えだけを採る
  // (src/logic/audio.ts の seeListing)。
  const tickets = useRef(0);

  /** 出力デバイスの一覧を読む (`aoto --live audio-devices`)。読めなければ、欄に理由が出る。 */
  const list = useCallback(async () => {
    tickets.current += 1;
    const ticket = tickets.current;
    const outcome = await execute(AUDIO_DEVICES);
    if (outcome.ok && outcome.view.audio !== undefined) notice({ kind: "heard", report: outcome.view.audio });
    notice({ kind: "listed", listing: listingOf(ticket, outcome) });
  }, [notice]);

  // 最後に一覧を読んだときに知っていた、いちばん新しい出来事の番号。
  const listedFor = useRef(0);

  /**
   * 欄を開いているあいだ、`status` が新しい出来事を運んでいたら、一覧を読み直す (デバイスが増えた・減った・替わったのかも
   * しれない)。出来事 1 つにつき 1 度: 同じ出来事が、依頼の答えと知らせの両方で届いても、読むのは 1 度。
   */
  const relist = useCallback(
    (status: AudioStatus | null) => {
      const news = newsSince(listedFor.current, status);
      if (!preferences || news === null) return;
      listedFor.current = news;
      void list();
    },
    [preferences, list],
  );

  /** 音声の状態を読む (`aoto --live audio-status`)。デバイスは調べないので、一覧を読めないときでも読める。 */
  const hear = useCallback(async () => {
    const outcome = await execute(AUDIO_STATUS);
    if (!outcome.ok) notice({ kind: "unheard", error: refusalText(outcome.refusal) });
    else if (outcome.view.audio !== undefined) notice({ kind: "heard", report: outcome.view.audio });
  }, [notice]);

  // 最後に届いた知らせの状態。列で待っている設定の依頼は、押したあとに届いた知らせも踏まえて作る。
  const latest = useRef<AudioStatus | null>(null);

  useAudioSync({
    // 起動したときに読むのは、状態だけ (下の帯に出す)。一覧は、欄を開いたときに読む。
    load: () => {
      void hear();
    },
    onChanged: (status) => {
      latest.current = status;
      notice({ kind: "audio", status });
      relist(status);
    },
  });

  const request = useCallback(
    (build: (answered: View | null) => OutsideRequest | null, ends: Ends = {}) => {
      const perform = async () => {
        const delivery = await send(build);
        told(ends, delivery.sent && delivery.outcome.ok);
        if (!delivery.sent) return;
        // 断られたのは、見ていた一覧が古かったから (デバイスが抜かれた、など)。読み直す。
        // 通ったら、答えが運んできた出来事 (設定を変えた、開き直した) で読み直す。
        if (delivery.outcome.ok) relist(delivery.outcome.view.audio?.status ?? null);
        else await list();
      };
      void perform();
    },
    [send, list, relist],
  );

  const set = useCallback(
    (choice: AudioChoice, ends?: Ends) => {
      request((answered) => {
        // 押したときの設定・前の依頼の答え・知らせのうち、いちばん新しいもの (番号で決まる) から作る。
        const newest = [answered?.audio?.status, latest.current].reduce<AudioSeen>(
          (seen, status) => (status ? seeStatus(seen, status) : seen),
          audio,
        );
        const change = choice(newest);
        return change === null ? null : audioSet(change);
      }, ends);
    },
    [request, audio],
  );

  const restart = useCallback(() => {
    request(() => AUDIO_RESTART);
  }, [request]);

  const show = useCallback(
    (open: boolean) => {
      notice({ kind: "preferences", open });
      if (!open) return;
      // いま知っている出来事までは、この読みで見たことになる。
      listedFor.current = Math.max(listedFor.current, lastEventSerial(audio.status));
      void list();
    },
    [notice, list, audio.status],
  );

  return { set, restart, show, send };
}
