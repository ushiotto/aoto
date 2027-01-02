// ファイルを扱う依頼 (音声ファイル、開く・保存・終える・取り戻す) は、送る直前にアプリの状態を読み直して、その状態を前提に送る。
// 読み直した文書は、押したときに見ていた文書とは限らない: ID も中身も同じ、別の文書かもしれない。だから、Command (src/logic/premise.ts) と同じに、種類ごとに
// 何を当てにしているかを書き、確かめたもの ({@link Stated}) しか送れないようにする。
import type { Request, View } from "../types";
import { sameAsset } from "./premiseParts";
import { blankThere, emptyThere, intoObjection, recordObjection, slotTaken, spreadObjection } from "./premiseInto";
import type { DocumentRequest } from "./request";

/** ファイルを扱う依頼のうち、押したときに決まっているところ (選ぶファイルと、添える前提を除いたもの)。 */
type Aimed<R> = R extends R ? Omit<R, "path" | "expected_document" | "expected_revision"> : never;
export type Aim = Aimed<DocumentRequest>;

const ANOTHER_DOCUMENT = "別の文書に替わりました。何も送っていません";
const ANOTHER_CONTENT = "見ていた音声ファイルが、もう無いか、別の中身に替わっています。一覧から選び直してください";
const NO_JOURNAL = "その作業は、もう残っていません";

/** 残っている作業 `journal` が、見ていた一覧と、いまの一覧の、どちらにもあるか。 */
const journalThere = (journal: string, ...views: readonly View[]) =>
  views.every((view) => view.recovery?.some((entry) => entry.journal === journal) === true);

/**
 * `aim` の依頼を送れない理由。`seen` は、押した (確かめた) ときに見ていた表示、`now` は、送る直前に読んだ表示。送ってよければ
 * null。ファイルを選んでもらう前に、これで確かめる。種類を足すと、ここに書くまで型が通らない。
 */
export function objection(aim: Aim, seen: View, now: View): string | null {
  if (seen.document !== now.document) return ANOTHER_DOCUMENT;
  switch (aim.op) {
    case "asset_locate": {
      const { asset } = aim;
      const same = typeof asset !== "number" && sameAsset({ asset }, { seen: seen.project, now: now.project });
      return same ? null : ANOTHER_CONTENT;
    }
    case "asset_import":
      return aim.into === undefined ? null : intoObjection(aim.into, seen, now);
    case "assets_import": {
      const { files, into } = aim.order;
      return into === undefined ? null : spreadObjection(into, files.length, seen, now);
    }
    case "record_start":
      return recordObjection(aim.slot, seen, now);
    case "take_recover":
      return emptyThere(aim.slot, now) ? null : slotTaken(aim.slot, now);
    case "recover":
    case "recovery_discard":
      return journalThere(aim.journal, seen, now) ? null : NO_JOURNAL;
    // 文書そのものと、その音声ファイルすべてについてのもの。テイクの名前は使い回さないので、どれのことかはアプリが確かめる。
    // プリセットを当てるチェーンは、続けて押した分を数えに入れて、`chainChanged` (src/logic/presets.ts) が確かめる。ライブラリの中身は、アプリが確かめる。
    // バウンスするトラックや、表を鳴らすトラック、切るクリップのシーンは ID で指し、もう無ければ、アプリが断る。
    case "new":
    case "open":
    case "save":
    case "quit":
    case "asset_verify":
    case "asset_unused":
    case "asset_purge":
    case "asset_restore":
    case "asset_collect":
    case "take_discard":
    case "preset_save":
    case "preset_load":
    case "preset_rename":
    case "preset_delete":
    case "library_set":
    case "bounce":
    case "table_cut":
    case "clip_slice":
      return null;
    case "midi_import":
      return blankThere(aim.order, now) ? null : slotTaken(aim.order, now);
    default:
      return aim satisfies never;
  }
}

declare const STATED: unique symbol;
/** 何を当てにしているかを確かめた、ファイルを扱う依頼。{@link stated} でしか作れない (そのままの `Request` では、型が通らない)。 */
export type Stated = DocumentRequest & { readonly [STATED]: true };

const checked = new WeakSet<Request>();
const isStated = (request: DocumentRequest): request is Stated => checked.has(request);

/** `request` を、確かめたものにする。当てにしていることが崩れていたら null (送らない)。 */
export function stated(request: DocumentRequest, seen: View, now: View): Stated | null {
  if (objection(request, seen, now) !== null) return null;
  checked.add(request);
  return isStated(request) ? request : null;
}
