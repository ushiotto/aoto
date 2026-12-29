import { useLayoutEffect, useRef } from "react";

/** いまの値を、あとで (答えが来たときに) 見る口。`mark` は、描き直す前に、もう変えたことにする。 */
export function useLatest<T>(value: T): { read: () => T; mark: (value: T) => void } {
  const latest = useRef(value);
  useLayoutEffect(() => {
    latest.current = value;
  }, [value]);
  return {
    read: () => latest.current,
    mark: (next) => {
      latest.current = next;
    },
  };
}
