import { useEffect, useEffectEvent } from "react";
import type { PresetActions } from "./usePresets";

/** 欄が出ているあいだ、プリセットの一覧を新しくしておく: 出たときに読み、画面の外がライブラリを変えたら読み直す。 */
export function useLibrary({ watch }: Pick<PresetActions, "watch">): void {
  // 表示が替わると `watch` も作り直されるが、読むのは、出たときの 1 度だけ。
  const begin = useEffectEvent(watch);
  useEffect(() => begin(), []);
}
