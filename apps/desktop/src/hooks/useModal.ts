import { useLayoutEffect } from "react";
import { isModal } from "../logic/dialogs";
import { focusRegion, heirOf, placeOf, useFocusKeeper } from "./useFocusKeeper";
import { KEY_TARGETS } from "./useKeyTarget";

/**
 * ダイアログが出ている ({@link isModal}) あいだのこと。返すのは、出ているか。出たら、途中のドラッグをやめさせ、フォーカスのあった場所を覚える。
 * すべて閉じたら、そこへ戻す。ダイアログの段が替わっても、出たままなので、覚えるのは最初の 1 度だけ。
 *
 * 画面の部品ではなく、作り直されないところ (src/hooks/useSession.ts) から呼ぶ。ダイアログがフォーカスを取るのは
 * effect (src/hooks/useFocusOnMount.ts) なので、その前の layout effect で読む。
 */
export function useModal(state: Parameters<typeof isModal>[0]): boolean {
  const modal = isModal(state);
  useFocusKeeper();
  useLayoutEffect(() => {
    const origin = modal ? document.activeElement : null;
    const place = origin && placeOf(origin);
    if (modal) KEY_TARGETS.interrupt();
    return () => {
      if (!(origin instanceof HTMLElement) || origin === document.body) return;
      // 出ているあいだに消えていたら、そこを継ぐものへ。
      if (origin.isConnected) origin.focus();
      else if (place) focusRegion(heirOf(place));
    };
  }, [modal]);
  return modal;
}
