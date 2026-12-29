// 届いた表示 (View) のうち、どれが新しいか。応答とイベントは、アプリが実行した順に届くとは限らない。
import type { DocumentId, Job, ProtectionChange, View } from "../types";
import { lineIn, withLine } from "./lineContent";
import { contentIn, withContent } from "./clipContent";
import { withSongs } from "./songContent";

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
 * 出どころが同じなら、文書が違っても番号で比べる (新規のあとに遅れて届いた、前の文書の最初の表示は、古い)。
 */
export function isNewer(incoming: Stamped, shown: Stamped | null): boolean {
  if (shown === null) return sequenceOf(incoming) !== null;
  return (compareSeen(incoming, shown) ?? 0) > 0;
}

/** どの状態のものかが分かるもの: 表示か、アプリからの知らせ。 */
type Stamped = Pick<View, "document" | "sequence">;

/** `incoming` は、`shown` より新しい (正)・同じ (0)・古い (負)。`incoming` の番号が読めなければ null。決まりは {@link isNewer}。 */
export function compareSeen(incoming: Stamped, shown: Stamped): number | null {
  const arrived = sequenceOf(incoming);
  if (arrived === null) return null;
  const drawn = sequenceOf(shown);
  if (drawn === null || originOf(incoming.document) !== originOf(shown.document) || arrived > drawn) return 1;
  return arrived === drawn ? 0 : -1;
}

/** `shown` に、`incoming` に付いてきたクリップの中身と、線の点と、無かった曲の並びを足したもの。`shown` のときのものでなければ、足さない。 */
export const completed = (shown: View, incoming: View): View =>
  withSongs(withLine(withContent(shown, contentIn(incoming)), lineIn(incoming)), incoming);

/** 同じアプリの、同じ番号の表示か。プロジェクトは同じ中身で、ディスクの上のファイルの状態だけが違いうる。 */
export function isSame(incoming: View, shown: View): boolean {
  const arrived = sequenceOf(incoming);
  return arrived !== null && incoming.document === shown.document && arrived === sequenceOf(shown);
}

/**
 * 同じ状態の表示 ({@link isSame}) から、答えるたびにディスクを見直して入れるもの (音声ファイルの状態と、読み込みの状態) だけを
 * 採ったもの。
 */
export function refreshed(shown: View, incoming: View): View {
  const { asset_files: _files, asset_folder: _folder, asset_help: _help, samples: _samples, ...rest } = shown;
  const { asset_files: files, asset_folder: folder, asset_help: help, samples } = incoming;
  return {
    ...rest,
    ...(files && { asset_files: files }),
    ...(folder !== undefined && { asset_folder: folder }),
    ...(help !== undefined && { asset_help: help }),
    ...(samples && { samples }),
  };
}

/** アプリが書く通し番号の形: 10 進の数字だけで、余分な 0 を前に付けない (`aoto_ipc::View` の `sequence`)。 */
const SEQUENCE = /^(?:0|[1-9]\d*)$/u;

/**
 * 表示の通し番号。アプリが書く形でなければ null: 空の文字列・符号つき・0 で始まる数・数字でない文字は、番号として読まない
 * (`BigInt("")` は 0 になり、`BigInt("x")` は例外になる。どちらにも頼らない)。番号の読めない表示は、描かない。
 */
export function sequenceOf(view: Pick<View, "sequence">): bigint | null {
  return SEQUENCE.test(view.sequence) ? BigInt(view.sequence) : null;
}

/** 依頼なしの知らせ `incoming` が、前に採った知らせ `taken` より古いか。起動し直したアプリの知らせは、古くない。 */
export function isOlderNotice(incoming: ProtectionChange, taken: ProtectionChange | null): boolean {
  if (taken === null || originOf(incoming.document) !== originOf(taken.document)) return false;
  const arrived = sequenceOf(incoming);
  const newest = sequenceOf(taken);
  return arrived === null || (newest !== null && arrived < newest);
}

/**
 * 依頼なしの知らせ (`told`) が、表示 `shown` と同じ状態か、それよりあとの状態のものか。出どころ (アプリの起動) が違えば、
 * 比べられないので、違うものとして扱う。
 */
export function isAsNewAs(told: Pick<ProtectionChange, "document" | "sequence">, shown: View): boolean {
  if (originOf(told.document) !== originOf(shown.document)) return false;
  const arrived = sequenceOf(told);
  const drawn = sequenceOf(shown);
  return arrived !== null && drawn !== null && arrived >= drawn;
}

/** 出している仕事 `shown` を、届いた表示のとおりにする。どの表示にも、そのとき進んでいた仕事が入っている。 */
export function jobSeen(shown: Job | null, { job }: { job?: Job | undefined }): Job | null {
  // 終わった仕事のことを尋ねた答え。ほかに進んでいる仕事があるかは、言っていない。
  if (job?.state === "done") return shown?.id === job.id ? null : shown;
  return job ?? null;
}
