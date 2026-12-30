// 画面の状態のうち、音声ファイルについて、頼んで分かったこと: 中身まで確かめた結果と、片づけの答え。DOM に依存しない。
import type { DocumentId, LeftBehind, Request, View } from "../types";
import { checkedAfter, resultIn, stillChecked, type Checked } from "./assetCheck";
import { housekeepingAfter, type Housekeeping } from "./housekeeping";

export interface FileNotes {
  /** 中身まで確かめた、いちばん新しい結果 (いまの表示に当てはまるものだけ: src/logic/assetCheck.ts)。 */
  checked: Checked | null;
  /** 片づけの、いちばん新しい答え (いまの表示に当てはまるかは、出すときに見る: src/logic/housekeeping.ts)。 */
  tidied: Housekeeping | null;
  /** 写せずに、もとのフォルダに残ったファイル。片づけるか、別の文書に替わるまで。 */
  behind: Behind | null;
}
/** 保存・取り戻す・集めるが、行き先に写せなかったファイルと、その文書。 */
export interface Behind extends LeftBehind {
  document: DocumentId;
}
/** 写せなかったファイルの知らせを、片づける。 */
export interface BehindNotice {
  kind: "behind_closed";
}
export const NO_FILE_NOTES: FileNotes = { checked: null, tidied: null, behind: null };

/** 写せなかったファイルを、答えで言う依頼。 */
const LEAVING: ReadonlySet<Request["op"]> = new Set(["save", "recover", "asset_collect"]);

/** 通った依頼 `request` のあとの、写せなかったファイル。同じ種類の依頼が、残さずに通れば、消える。 */
function behindAfter(behind: Behind | null, request: Request, answer: View): Behind | null {
  if (!LEAVING.has(request.op)) return behind;
  const { left_behind: left, document } = answer;
  return left === undefined ? null : { ...left, document };
}

type Shown = FileNotes & { view: View | null };

/** 表示が `after` に替わったあとも、まだ言えること。 */
export const notesUnder = ({ checked, behind, view }: Shown, after: View): Pick<FileNotes, "checked" | "behind"> => ({
  checked: stillChecked(checked, view, after),
  behind: behind?.document === after.document ? behind : null,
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
  const behind = behindAfter(state.behind, request, answer);
  const isSame = checked === state.checked && tidied === state.tidied && behind === state.behind;
  return isSame ? state : { ...state, checked, tidied, behind };
}
