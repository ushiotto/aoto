import { useState, type RefObject } from "react";
import { askingNow, type HeadMode } from "../logic/trackEdit";
import { useLanding } from "./useLanding";

/** 見出しの中の、書き換え・確認を始めるボタン。 */
type Origin = ".track-name" | ".track-remove";

/** トラックの見出しの状態。`members` は、消すと一緒に消える中身 (src/logic/routing.ts の `keyOf`)。 */
export function useHeadMode(members: string): {
  /** ふだんの見出しに付ける。 */
  root: RefObject<HTMLDivElement | null>;
  mode: HeadMode;
  setMode: (mode: HeadMode) => void;
  /** 書き換えと確認を、自分で終えた。フォーカスは、始めたボタンに戻る。 */
  end: (origin: Origin) => void;
} {
  const [set, setMode] = useState<HeadMode>("idle");
  const mode = askingNow(set, members);
  if (mode !== set) setMode(mode);
  const { root, land } = useLanding<HTMLDivElement, Origin>((head, at) =>
    at === null ? null : head.querySelector<HTMLElement>(at),
  );
  const end = (origin: Origin) => {
    setMode("idle");
    land(origin);
  };
  return { root, mode, setMode, end };
}
