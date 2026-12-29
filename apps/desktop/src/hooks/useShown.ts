import { useEffect, useState } from "react";
import { isPlaced, slotAttribute, type Chosen } from "../logic/slots";
import type { DocumentSession } from "./useDocumentSession";
import { focusRegion } from "./useFocusKeeper";

/** 選んだもののあるところに、フォーカスを置く: スロットか、曲の画面。 */
function focusOn(at: Chosen): void {
  if (isPlaced(at)) focusRegion(document.querySelector<HTMLElement>("main.song"));
  else document.querySelector<HTMLElement>(`[data-slot="${slotAttribute(at)["data-slot"]}"]`)?.focus();
}

/** スロットか配置を選び、その画面を開いて、見えるところへ出し、フォーカスを置く。 */
export function useShown({ select, showSong }: Pick<DocumentSession, "select" | "showSong">): (at: Chosen) => void {
  const [shown, setShown] = useState<{ at: Chosen } | null>(null);
  // 画面が替わり、スロットか曲が描かれたあとで。
  useEffect(() => {
    if (shown !== null) focusOn(shown.at);
  }, [shown]);
  return (at) => {
    showSong(isPlaced(at));
    select(at);
    setShown({ at });
  };
}
