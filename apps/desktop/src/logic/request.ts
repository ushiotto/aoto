// アプリに送る依頼の組み立て。画面からの依頼には、必ず「見ていた文書と revision」を添える。
import type { DocumentId, Expected, FileIdentity, Request, Revision, View } from "../types";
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

/**
 * つまみを掴んで動かしているあいだの依頼。値が 1 つならふつうの依頼、2 つ (EQ のハンドルの周波数とゲイン) なら、まとめて
 * 1 つの依頼にする: どちらかだけが通ることも、Undo が 2 回になることもない。
 */
export function turnRequest(commands: readonly ScreenCommand[], believed: Believed, gesture: string): Request {
  const [only, ...others] = commands;
  if (only !== undefined && others.length === 0) return dispatchRequest(only, believed, gesture);
  return { op: "batch", commands: [...commands], ...expecting(believed), gesture };
}

/** 新規・開く・保存。CLI (`aoto --live new / open / save`) が送るものと同じ形。 */
export type FileRequest = Extract<Request, { op: "new" | "open" | "save" }>;

/**
 * `path` に保存する。場所は、いつも書いて送る。`overwrite` は、確かめたうえで置き換える版 (アプリは、ファイルがいまもその版の
 * ときだけ置き換える)。書かなければ、知らない中身のファイルがあると断られる。
 */
export const saveRequest = (seen: View, path: string, overwrite?: FileIdentity): FileRequest => ({
  op: "save",
  path,
  ...(overwrite === undefined ? {} : { overwrite }),
  ...expecting(believedOf(seen)),
});

/** `path` を開く。保存していない変更は捨てられるので、`seen` は、捨ててよいか確かめたときの表示。 */
export const openRequest = (seen: View, path: string): FileRequest => ({
  op: "open",
  path,
  ...expecting(believedOf(seen)),
});

/** 前の起動が残した作業を取り戻す・捨てる依頼。 */
export type RecoveryRequest = Extract<Request, { op: "recover" | "recovery_discard" }>;

/** 作業 `journal` を取り戻す。`force` は、ファイルの中身が作業を始めたときと違っても取り戻す (確かめたあとだけ)。 */
export const recoverRequest = (seen: View, journal: DocumentId, force: boolean): RecoveryRequest => ({
  op: "recover",
  journal,
  ...(force ? { force } : {}),
  ...expecting(believedOf(seen)),
});

/** 作業 `journal` を、取り戻さずに捨てる。 */
export const discardRequest = (seen: View, journal: DocumentId): RecoveryRequest => ({
  op: "recovery_discard",
  journal,
  ...expecting(believedOf(seen)),
});
