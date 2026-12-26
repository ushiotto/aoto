import { useId, useRef, useState, type RefObject } from "react";

/** ボタンで開け閉めする欄。 */
export interface Panel {
  open: boolean;
  /** 欄の要素に付ける。 */
  id: string;
  /** 開くボタンに付ける。 */
  opener: RefObject<HTMLButtonElement | null>;
  show: () => void;
  /** 閉じる。フォーカスが欄の中にあったら、開いたボタンへ戻す (欄と一緒に消えて、行き先を失わないように)。 */
  close: () => void;
  toggle: () => void;
}

export function usePanel(): Panel {
  const [open, setOpen] = useState(false);
  const id = useId();
  const opener = useRef<HTMLButtonElement>(null);
  const show = () => {
    setOpen(true);
  };
  const close = () => {
    if (document.querySelector(`[id="${id}"]`)?.contains(document.activeElement) === true) opener.current?.focus();
    setOpen(false);
  };
  return { open, id, opener, show, close, toggle: open ? close : show };
}
