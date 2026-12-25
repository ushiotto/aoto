import { useEffect, useEffectEvent } from "react";
import { onAudioChanged } from "../api";
import type { AudioStatus } from "../types";

interface Handlers {
  /** いまの音声の状態とデバイスの一覧を読む。 */
  load: () => void;
  /** 音声の状態が変わった (画面の外から設定された、デバイスがいなくなった、立て直した)。 */
  onChanged: (status: AudioStatus) => void;
}

/**
 * 音声の状態の知らせを受け取りはじめ、それから今の状態を読む (src/hooks/useViewSync.ts と同じ順: 先に読むと、
 * 読んでから購読が成り立つまでのあいだの変化が届かない)。どちらが新しいかは、状態の番号で決まる (src/logic/audio.ts)。
 */
export function useAudioSync(handlers: Handlers): void {
  const load = useEffectEvent(handlers.load);
  const onChanged = useEffectEvent(handlers.onChanged);
  useEffect(() => {
    let unmounted = false;
    let stop = () => {};
    const start = async () => {
      // 購読できなくても、いまの状態は読む (ひとりでに起きた変化が届かないだけで、設定はできる)。
      stop = await onAudioChanged(onChanged).catch(() => stop);
      if (unmounted) stop();
      else load();
    };
    void start();
    return () => {
      unmounted = true;
      stop();
    };
  }, []);
}
