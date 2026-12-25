// アプリに送る依頼の組み立て。画面からの依頼には、必ず「見ていた文書と revision」を添える。
import type { DocumentId, Expected, Request, Revision, View } from "../types";
import type { ScreenCommand } from "./action";

/** 画面が見ていた文書と、その revision。依頼の前提になる。 */
export interface Believed {
  document: DocumentId;
  revision: Revision;
}

export const believedOf = (view: View): Believed => ({ document: view.document, revision: view.revision });

/** 依頼に添える前提。アプリは、いまの文書と revision がこれと違えば、何も変えずに断る (`stale`)。 */
export const expecting = (believed: Believed): Required<Expected> => ({
  expected_document: believed.document,
  expected_revision: believed.revision,
});

/** いまの状態を読む。何も変えないので、前提は要らない。 */
export const SHOW: Request = { op: "show" };

/**
 * Command 1 つを実行する依頼。`gesture` は、つまみを続けて動かしたときの合言葉 (src/logic/gesture.ts)。
 * 画面が送る Command は、対象を ID で指すものだけ ({@link ScreenCommand})。
 */
export function dispatchRequest(command: ScreenCommand, believed: Believed, gesture?: string): Request {
  const request: Request = { op: "dispatch", command, ...expecting(believed) };
  return gesture === undefined ? request : { ...request, gesture };
}

/** 新規・開く・保存。CLI (`aoto --live new / open / save`) が送るものと同じ形。 */
export type FileRequest = Exclude<Request, { op: "show" | "dispatch" | "batch" }>;
