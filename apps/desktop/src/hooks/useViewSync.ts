import { useEffect, useEffectEvent } from "react";
import { onExternalChange } from "../api";
import type { ExternalChange } from "../types";

interface Handlers {
  /** いまの状態を読む。 */
  load: () => void;
  /** CLI など、画面の外から来た変更。 */
  onExternal: (change: ExternalChange) => void;
}

/** 起動時に今の状態を読み、そのあとは画面の外から来た変更を受け取り続ける。 */
export function useViewSync(handlers: Handlers): void {
  const load = useEffectEvent(handlers.load);
  const onExternal = useEffectEvent(handlers.onExternal);
  useEffect(() => {
    load();
    return onExternalChange(onExternal);
  }, []);
}
