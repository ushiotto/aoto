// 音声ファイルの片づけ: 使われていないファイルを調べる・隔離する・戻す (`asset_unused` / `asset_purge` / `asset_restore`)。DOM に依存しない。
//
// 並ぶのは、頼んだときに見えたもの。隔離するのは、押したときにアプリが調べ直して、どこからも使われていないと確かめたものだけなので、並んでいたものと
// 違うことがある。だから、したことは、いつもアプリの答えから言う。
import type { AssetFile, AssetReport, QuarantinedAssets, Request, ResultOf, View } from "../types";
import { isResultOf, placeOf } from "./assetCheck";
import { formatBytes } from "./bytes";
import { formatWhen } from "./recoveryDialog";

/** 隔離してから、aoto が消してよくなるまでの日数 (アプリの期限と同じ。crates/aoto-harness/tests/gui_dialogs/tidying.rs が、本物のアプリと突き合わせる)。 */
export const KEPT_DAYS = 30;
const DAY_MS = 24 * 60 * 60 * 1000;

/** 片づけの答えと、それがどの文書・保存先・revision のものか。 */
export interface Housekeeping {
  of: ResultOf;
  report: AssetReport;
}

const TIDYING: ReadonlySet<Request["op"]> = new Set(["asset_unused", "asset_purge", "asset_restore"]);
/** ファイルを足すので、隔離や使われていないものの並びが変わりうる依頼。 */
const FILLING: ReadonlySet<Request["op"]> = new Set(["asset_import", "asset_locate", "asset_collect"]);

/** `view` にいま当てはまる答え。別の文書・保存先・revision のものなら null。 */
export const housekeepingFor = (kept: Housekeeping | null, view: View): Housekeeping | null =>
  kept !== null && isResultOf(kept.of, view) ? kept : null;

/** 通った依頼 `request` と、その答え `answer` のあとに覚えておくもの。 */
export function housekeepingAfter(kept: Housekeeping | null, request: Request, answer: View): Housekeeping | null {
  if (FILLING.has(request.op)) return null;
  const report = answer.asset_report;
  if (!TIDYING.has(request.op) || report === undefined) return kept;
  return { of: answer.result_of ?? placeOf(answer), report };
}

/** ファイルの数と、合計の大きさ (`3 ファイル、12.0 MiB`)。 */
export const amountText = (files: readonly AssetFile[]): string =>
  `${files.length} ファイル、${formatBytes(files.reduce((sum, { bytes }) => sum + bytes, 0))}`;

/** 隔離のフォルダの期限が、`now` に来ているか。書き付けを読めないものは、期限が来ても消えない。 */
const isDue = ({ at, problem }: QuarantinedAssets, now: number): boolean =>
  problem === undefined && now - Date.parse(at) >= KEPT_DAYS * DAY_MS;

/** 隔離を頼むと、`now` には消えるもの。なければ空。 */
export const dueFiles = ({ quarantine }: AssetReport, now: number): AssetFile[] =>
  quarantine.filter((batch) => isDue(batch, now)).flatMap(({ files }) => files);

/** ファイル `file` が入っている隔離のフォルダ。なければ null。 */
export const folderHolding = ({ quarantine }: AssetReport, file: string | null): string | null =>
  quarantine.find(({ files }) => files.some((own) => own.file === file))?.folder ?? null;

/** 隔離のフォルダ 1 つの行。 */
export interface QuarantineRow {
  folder: string;
  /** いつ、なぜ、いくつ。 */
  text: string;
  /** いつ消えてよくなるか、または、読めないわけ。 */
  fate: string;
  /** 中のファイルの名前。 */
  files: readonly string[];
}

/** 隔離にあるもの。新しいものが先。 */
export const quarantineRows = ({ quarantine }: AssetReport, now: number): QuarantineRow[] =>
  quarantine
    .toSorted((a, b) => b.at.localeCompare(a.at))
    .map((batch) => {
      const { folder, at, why, files, problem } = batch;
      const left = Math.ceil((Date.parse(at) + KEPT_DAYS * DAY_MS - now) / DAY_MS);
      const kept = isDue(batch, now) ? "期限が来ている。次に隔離するときに消える" : `あと ${left} 日は消えない`;
      return {
        folder,
        text: problem === undefined ? `${formatWhen(Date.parse(at))}、${why}、${amountText(files)}` : folder,
        fate: problem === undefined ? kept : `読めないので、触りません: ${problem}`,
        files: files.map(({ file }) => file),
      };
    });

/** 片づけがしたこと。していなければ空。 */
export function doneTexts({ moved_to: folder, unused, restored, removed }: AssetReport): string[] {
  return [
    ...(folder === undefined ? [] : [`${amountText(unused)} を隔離した`]),
    ...(restored.length === 0 ? [] : [`${amountText(restored)} を戻した`]),
    ...(removed.length === 0 ? [] : [`期限の来た ${amountText(removed)} を消した (戻せない)`]),
  ];
}

/** 使われていないファイル。隔離したあとの答えでは、もう隔離にあるので、空。 */
export const unusedIn = ({ moved_to: folder, unused }: AssetReport): readonly AssetFile[] =>
  folder === undefined ? unused : [];
