import { useEffect, useEffectEvent, useRef, useState, type RefObject } from "react";

export interface Landing<Root, At> {
  /** 中を探す要素に付ける。 */
  root: RefObject<Root | null>;
  /** フォーカスを `at` に置く。null なら、残ったものが無いとき。 */
  land: (at: At | null) => void;
}

/**
 * 一覧から 1 つ消した (確認を閉じた) あと、フォーカスを行き場のないままにしない: 描いたあとで、`find` が答える部品に置く。
 * 続けて同じところを頼んでも、そのたびに置く。
 */
export function useLanding<Root extends HTMLElement, At>(
  find: (root: Root, at: At | null) => HTMLElement | null,
): Landing<Root, At> {
  const root = useRef<Root>(null);
  const [asked, setAsked] = useState<{ at: At | null } | null>(null);
  const place = useEffectEvent((at: At | null) => {
    if (root.current !== null) find(root.current, at)?.focus();
  });
  useEffect(() => {
    if (asked !== null) place(asked.at);
  }, [asked]);
  return {
    root,
    land: (at) => {
      setAsked({ at });
    },
  };
}
