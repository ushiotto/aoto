import { useLayoutEffect } from "react";
import { KEY_TARGETS } from "./useKeyTarget";

/**
 * ダイアログが出ている (`modal`) あいだのこと。出たら、途中のドラッグをやめさせ、フォーカスのあった場所を覚える。
 * すべて閉じたら、そこへ戻す。ダイアログの段が替わっても、出たままなので、覚えるのは最初の 1 度だけ。
 *
 * 画面の部品ではなく、作り直されないところ (src/hooks/useSession.ts) から呼ぶ。ダイアログがフォーカスを取るのは
 * effect (src/hooks/useFocusOnMount.ts) なので、その前の layout effect で読む。
 */
export function useModal(modal: boolean): void {
  useLayoutEffect(() => {
    const origin = modal ? document.activeElement : null;
    if (modal) KEY_TARGETS.interrupt();
    return () => {
      // 出ているあいだに消えた要素には、戻らない。
      if (origin instanceof HTMLElement && origin.isConnected) origin.focus();
    };
  }, [modal]);
}
