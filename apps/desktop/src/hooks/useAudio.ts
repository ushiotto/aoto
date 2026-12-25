import { useCallback } from "react";
import { execute } from "../api";
import { AUDIO_DEVICES, AUDIO_RESTART, audioSet } from "../logic/audio";
import type { AudioChange, Request } from "../types";
import { useAudioSync } from "./useAudioSync";
import type { Session } from "./useSession";

export interface Audio {
  /** 音声の設定を変える。CLI の `aoto --live audio-set …` と同じ操作。 */
  set: (change: AudioChange | null) => void;
  /** 音声の流れを開き直す。CLI の `aoto --live audio-restart` と同じ操作。 */
  restart: () => void;
  /** 音声の設定の欄を開く・閉じる。開くときに、デバイスの一覧を読み直す。 */
  show: (open: boolean) => void;
}

/**
 * 音声の状態を読み、知らせを受け取り、設定の操作を送る。状態そのもの (音声の状態、デバイスの一覧、欄を開いているか) は
 * 画面全体の状態 (src/logic/session.ts) にあり、文書が替わっても変わらない。ここは、何も覚えない。
 * 設定と開き直しは、`session.send` で、ほかの依頼と同じ列に入れて送る (結果は下の帯に出る)。
 */
export function useAudio({ send, notice, preferences }: Pick<Session, "send" | "notice" | "preferences">): Audio {
  /** 出力デバイスの一覧と、音声の状態を読む (`aoto --live audio-devices`)。読めなくても、画面は使える。 */
  const read = useCallback(async () => {
    const outcome = await execute(AUDIO_DEVICES);
    if (outcome.ok && outcome.view.audio !== undefined) notice({ kind: "heard", report: outcome.view.audio });
  }, [notice]);

  useAudioSync({
    load: () => {
      void read();
    },
    onChanged: (status) => {
      notice({ kind: "audio", status });
      // デバイスが増えた・減ったのかもしれない。欄を開いているあいだは、一覧も読み直す。
      if (preferences) void read();
    },
  });

  const request = useCallback(
    (asked: Request) => {
      const perform = async () => {
        const delivery = await send(asked);
        // 断られたのは、見ていた一覧が古かったから (デバイスが抜かれた、など)。読み直す。
        if (delivery.sent && !delivery.outcome.ok) await read();
      };
      void perform();
    },
    [send, read],
  );

  const set = useCallback(
    (change: AudioChange | null) => {
      if (change !== null) request(audioSet(change));
    },
    [request],
  );

  const restart = useCallback(() => {
    request(AUDIO_RESTART);
  }, [request]);

  const show = useCallback(
    (open: boolean) => {
      notice({ kind: "preferences", open });
      if (open) void read();
    },
    [notice, read],
  );

  return { set, restart, show };
}
