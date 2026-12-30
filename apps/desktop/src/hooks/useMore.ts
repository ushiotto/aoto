import { useCallback, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { moreOf, type More } from "../logic/overflow";

interface MoreProps<Box> {
  ref: RefObject<Box | null>;
  onScroll: () => void;
  "data-more": More;
}

/** スクロールする一覧に付けるもの。`rows` 行のうち、見えていない続きがある側を、`data-more` に出す (線は src/styles/session.css)。 */
export function useMore<Box extends HTMLElement>(rows: number): MoreProps<Box> {
  const ref = useRef<Box>(null);
  const [more, setMore] = useState<More>("none");
  const measure = useCallback(() => {
    if (ref.current !== null) setMore(moreOf(ref.current));
  }, []);
  useLayoutEffect(measure, [measure, rows]);
  useLayoutEffect(() => {
    const observer = new ResizeObserver(measure);
    if (ref.current !== null) observer.observe(ref.current);
    return () => {
      observer.disconnect();
    };
  }, [measure]);
  return { ref, onScroll: measure, "data-more": more };
}
