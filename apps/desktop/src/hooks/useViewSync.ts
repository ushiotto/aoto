import { useEffect, useEffectEvent } from "react";
import { onExternalChange, onJobChanged, onJobEnded, onPlayheadMoved, onProtectionChanged } from "../api";
import type { ExternalChange, JobChange, JobEnd, PlayheadChange, ProtectionChange } from "../types";

interface Handlers {
  /** いまの状態を読む。 */
  load: () => void;
  /** CLI など、画面の外から来た変更。 */
  onExternal: (change: ExternalChange) => void;
  /** 再生位置の訂正。 */
  onMoved: (change: PlayheadChange) => void;
  /** 依頼なしで、守りの状態が変わった。 */
  onProtection: (change: ProtectionChange) => void;
  /** 進んでいる仕事が変わった。 */
  onJob: (change: JobChange) => void;
  /** 画面が始めた仕事が終わった。 */
  onJobEnd: (end: JobEnd) => void;
}

/** 購読できなかったときの、購読解除。 */
const none = () => () => {};

/**
 * 画面の外から来た変更と、再生位置の訂正を受け取りはじめ、それから今の状態を読む。
 *
 * 順番が大事: 先に読むと、読んでから購読が成り立つまでのあいだに起きた変更は、どこからも届かない
 * (画面は、次の変更が来るまで古いまま)。購読してから読めば、そのあいだの変更は通知で届き、読んだ表示と
 * どちらが新しいかは、通し番号で決まる (src/logic/viewOrder.ts)。
 */
export function useViewSync(handlers: Handlers): void {
  const load = useEffectEvent(handlers.load);
  const onExternal = useEffectEvent(handlers.onExternal);
  const onMoved = useEffectEvent(handlers.onMoved);
  const onProtection = useEffectEvent(handlers.onProtection);
  const onJob = useEffectEvent(handlers.onJob);
  const onJobEnd = useEffectEvent(handlers.onJobEnd);
  useEffect(() => {
    let unmounted = false;
    let stops: (() => void)[] = [];
    const stop = () => {
      for (const each of stops) each();
    };
    const start = async () => {
      // 購読できなくても、いまの状態は読む (画面の外からの変更が届かないだけで、画面は使える)。
      stops = await Promise.all([
        onExternalChange(onExternal).catch(none),
        onPlayheadMoved(onMoved).catch(none),
        onProtectionChanged(onProtection).catch(none),
        onJobChanged(onJob).catch(none),
        onJobEnded(onJobEnd).catch(none),
      ]);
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
