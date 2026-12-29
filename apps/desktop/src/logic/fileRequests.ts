// ファイルの操作 (新規・開く・保存) を、人に尋ねながら依頼にする。React にも Tauri にも依存しない。
import type { View } from "../types";
import type { Laid } from "./performing";
import { objection, stated, type Stated } from "./premiseFiles";
import { believedOf, expecting, openRequest, saveRequest, type FileRequest } from "./request";

/** 文書を入れ替える・保存する操作。依頼 1 つになる ({@link fileRequestFor})。 */
export type DocumentAction = "new" | "open" | "save" | "save_as";

/**
 * ファイルの操作。`close` (窓を閉じる = アプリを終える) は、保存していない変更や送り終えていない操作を確かめてから、
 * 終える依頼を送る (src/logic/close.ts)。
 */
export type FileAction = DocumentAction | "close";

/** ファイルの操作すべて。 */
export const FILE_ACTIONS: readonly FileAction[] = ["new", "open", "save", "save_as", "close"];

/** ファイル操作の途中で人に尋ねること。 */
export interface FilePrompts {
  /** 捨ててよいか。`problem` は、先に言っておくこと。 */
  confirmDiscard: (problem: string | null) => Promise<boolean>;
  pickFileToOpen: () => Promise<string | null>;
  pickFileToSave: (current: string | null) => Promise<string | null>;
}

/** いまの文書から離れる操作か。 */
const leaves = (action: DocumentAction) => action === "new" || action === "open";

/**
 * ファイル操作を、アプリに送る依頼にする。途中でやめたら null。
 * 保存していない変更があるときに新規・開くをするなら、先に捨ててよいか確かめる。
 *
 * 依頼には、確かめたときの状態 (`current` の文書と revision) を前提として添える。ファイルを選んでいるあいだに
 * CLI が編集したり別の文書に替えたりしていたら、アプリは何も捨てずに断る (確かめていない変更を捨てない)。
 *
 * 保存先は、いつも場所を書いて送る (「いま開いているファイルに」とは頼まない)。別のクライアントが保存先を変えても
 * revision は変わらないので、場所を書かないと、見ていたのと別のファイルに書くことがある。
 *
 * 保存は、「上書きする」とは言わずに送る: 保存先に、知らない中身のファイルがあれば、アプリが断る (保存ダイアログが
 * 「置き換えますか」と確かめていても、確かめたあとで別のファイルが作られているかもしれない)。断られたら、そこにある版を
 * 見せて、置き換えるかを選んでもらう (src/logic/conflict.ts)。
 */
export async function fileRequestFor(
  action: DocumentAction,
  current: View,
  prompts: FilePrompts,
  problem: string | null = null,
): Promise<FileRequest | null> {
  const asks = leaves(action) && (current.dirty || problem !== null);
  if (asks && !(await prompts.confirmDiscard(problem))) return null;
  if (action === "new") return { op: "new", ...expecting(believedOf(current)) };
  if (action === "open") {
    const path = await prompts.pickFileToOpen();
    return path === null ? null : openRequest(current, path);
  }
  const path = action === "save" && current.path !== null ? current.path : await prompts.pickFileToSave(current.path);
  return path === null ? null : saveRequest(current, path);
}

/**
 * `pressed` を見て押したファイル操作の、送る依頼。`confirmed` は、そのあと読み直した表示: 別の文書に替わっていたら、何も尋ねずに
 * 理由 (`why`) を返す。途中でやめたら、依頼は null。
 *
 * 文書から離れるなら、録っている演奏を先に終えて曲に並べ (`lay`)、そのあとの状態について尋ねる。`base` は、依頼の前提にした表示。
 */
export async function fileOrder(
  action: DocumentAction,
  pressed: View,
  confirmed: View,
  { lay, ...prompts }: FilePrompts & { lay: (view: View) => Promise<Laid> },
): Promise<{ why: string } | { request: Stated | null; base: View }> {
  const why = objection({ op: action === "save_as" ? "save" : action }, pressed, confirmed);
  if (why !== null) return { why };
  const { view: base, problem } = leaves(action) ? await lay(confirmed) : { view: confirmed, problem: null };
  const request = await fileRequestFor(action, base, prompts, problem);
  return { request: request && stated(request, pressed, base), base };
}
