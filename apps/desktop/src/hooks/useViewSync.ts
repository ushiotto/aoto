import { useEffect, useEffectEvent } from "react";
import { getView, onExternalChange } from "../api";
import type { ExternalChange, View } from "../types";

interface Handlers {
  onLoaded: (view: View) => void;
  onLoadFailed: (error: unknown) => void;
  /** CLI など、画面の外から来た変更。 */
  onExternal: (change: ExternalChange) => void;
}

/** 起動時に今の状態を読み、そのあとは画面の外から来た変更を受け取り続ける。 */
export function useViewSync(handlers: Handlers): void {
  const onLoaded = useEffectEvent(handlers.onLoaded);
  const onLoadFailed = useEffectEvent(handlers.onLoadFailed);
  const onExternal = useEffectEvent(handlers.onExternal);
  useEffect(() => {
    getView().then(onLoaded, onLoadFailed);
    return onExternalChange(onExternal);
  }, []);
}
