import { useEffect, useEffectEvent } from "react";
import type { NewsPlace } from "../logic/presetNews";
import type { PresetActions } from "./usePresets";

/** 欄 `at` が出ているあいだ、プリセットの一覧を新しくしておく: 出たときに読み、画面の外がライブラリを変えたら読み直す。前に出ていたときの結果は残さない。 */
export function useLibrary({ watch }: Pick<PresetActions, "watch">, at: NewsPlace): void {
  // 表示が替わると `watch` も作り直されるが、読むのは、出たときの 1 度だけ。
  const begin = useEffectEvent(() => watch(at));
  useEffect(() => begin(), []);
}
