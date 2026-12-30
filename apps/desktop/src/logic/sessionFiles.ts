// 画面の状態のうち、音声ファイルについて、頼んで分かったこと: 中身まで確かめた結果と、片づけの答え。DOM に依存しない。
import type { Request, View } from "../types";
import { checkedAfter, resultIn, stillChecked, type Checked } from "./assetCheck";
import { housekeepingAfter, type Housekeeping } from "./housekeeping";

export interface FileNotes {
  /** 中身まで確かめた、いちばん新しい結果 (いまの表示に当てはまるものだけ: src/logic/assetCheck.ts)。 */
  checked: Checked | null;
  /** 片づけの、いちばん新しい答え (いまの表示に当てはまるかは、出すときに見る: src/logic/housekeeping.ts)。 */
  tidied: Housekeeping | null;
}
export const NO_FILE_NOTES: FileNotes = { checked: null, tidied: null };

type Shown = FileNotes & { view: View | null };

/** 表示が `after` に替わったあとも、まだ言えること。 */
export const notesUnder = ({ checked, view }: Shown, after: View): Pick<FileNotes, "checked"> => ({
  checked: stillChecked(checked, view, after),
});

/** 通った依頼 `request` で、新しくする: 直したかもしれないファイルの結果は忘れ、答えにある結果は、当てはまれば採る。 */
export function noted<S extends Shown>(state: S, request: Request | undefined, answer: View): S {
  if (request === undefined) return state;
  const found = resultIn(answer);
  const checked =
    found === null || state.view === null
      ? checkedAfter(state.checked, request)
      : stillChecked(found, answer, state.view);
  const tidied = housekeepingAfter(state.tidied, request, answer);
  return checked === state.checked && tidied === state.tidied ? state : { ...state, checked, tidied };
}
