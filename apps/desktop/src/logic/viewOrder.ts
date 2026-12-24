// 届いた表示 (View) のうち、どれが新しいか。応答とイベントは、アプリが実行した順に届くとは限らない。
import type { DocumentId, View } from "../types";

/**
 * 文書の名前 (`<出どころ>.<世代>`) の出どころ。アプリの起動 1 回ごとに変わる。
 */
function originOf(document: DocumentId): string {
  return document.slice(0, document.lastIndexOf("."));
}

/**
 * `incoming` は、いま表示している `shown` より新しいか。新しくなければ、描かずに捨てる。
 *
 * 比べるのは、アプリの通し番号 (`View.sequence`) だけ。何かを変えうる依頼 (編集・再生・保存・新規・開く) が通るたびに
 * 1 増え、文書が替わっても戻らないので、前の文書の表示は、いまの文書のどの表示よりも小さい。
 * `revision` と `runtime.revision` は、保存では変わらず、新規・開くで巻き戻るので使わない。
 * 同じ番号の表示は同じ中身なので、描き直さない。
 *
 * 通し番号は Rust では `u64`。JavaScript の数は 2⁵³ を超えると 1 つずつ数えられないので、10 進の文字列で届く。
 * ここでは `BigInt` にして比べる (桁を落とさない)。
 *
 * 出どころが違う表示は、起動し直したアプリのもの。通し番号は 0 から数え直されているので、比べずに採る。
 */
export function isNewer(incoming: View, shown: View | null): boolean {
  if (shown === null) return true;
  if (originOf(incoming.document) !== originOf(shown.document)) return true;
  return BigInt(incoming.sequence) > BigInt(shown.sequence);
}
