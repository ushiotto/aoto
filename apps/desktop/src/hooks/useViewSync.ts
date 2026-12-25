import { useEffect, useEffectEvent } from "react";
import { onExternalChange } from "../api";
import type { ExternalChange } from "../types";

interface Handlers {
  /** いまの状態を読む。 */
  load: () => void;
  /** CLI など、画面の外から来た変更。 */
  onExternal: (change: ExternalChange) => void;
}

/**
 * 画面の外から来た変更を受け取りはじめ、それから今の状態を読む。
 *
 * 順番が大事: 先に読むと、読んでから購読が成り立つまでのあいだに起きた変更は、どこからも届かない
 * (画面は、次の変更が来るまで古いまま)。購読してから読めば、そのあいだの変更は通知で届き、読んだ表示と
 * どちらが新しいかは、通し番号で決まる (src/logic/viewOrder.ts)。
 */
export function useViewSync(handlers: Handlers): void {
  const load = useEffectEvent(handlers.load);
  const onExternal = useEffectEvent(handlers.onExternal);
  useEffect(() => {
    let unmounted = false;
    let stop = () => {};
    const start = async () => {
      // 購読できなくても、いまの状態は読む (画面の外からの変更が届かないだけで、画面は使える)。
      stop = await onExternalChange(onExternal).catch(() => stop);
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
