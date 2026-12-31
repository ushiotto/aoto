// 音のフォルダと、見つけた音: 依頼と、画面に出す言葉。探す手順は soundSearch.ts。
import type { DiskRefusal, Request, SoundCursor, SoundEntry, SoundFolder, SoundProblem, SoundReport } from "../types";
import { fileName } from "./cli";
import { plain } from "./plainText";
import type { OutsideRequest } from "./request";
import { filterQuery, isFiltered, type SoundFilter } from "./soundFilter";
import type { SoundList } from "./soundPages";

/** 1 度に読む音の数。アプリが返す上限。 */
export const PAGE = 500;

export const SOUND_SCAN: OutsideRequest = { op: "sound_scan" };
export const addFolder = (path: string): OutsideRequest => ({ op: "sound_folder_add", path });
export const removeFolder = (path: string): OutsideRequest => ({ op: "sound_folder_remove", path });

/** 言葉 `words` を含み、`filter` に合う音を探す。`after` は、前のページの続きの印。 */
export const searchRequest = (words: string, filter: SoundFilter, after?: SoundCursor): OutsideRequest => ({
  op: "sound_search",
  ...(words === "" ? {} : { words }),
  ...filterQuery(filter),
  limit: PAGE,
  ...(after === undefined ? {} : { after }),
});

/** 画面の外から来た依頼 `request` のあとの状態。フォルダか索引を変えたなら、数を進める (開いている欄が探し直すしるし)。 */
export const soundedBy = <S extends { sounded: number }>(state: S, { op }: Request): S =>
  op === "sound_folder_add" || op === "sound_folder_remove" || op === "sound_scan"
    ? { ...state, sounded: state.sounded + 1 }
    : state;

/** 3 桁ごとに区切った数。 */
export const countText = (count: number): string => String(count).replaceAll(/\B(?=(?:\d{3})+$)/gu, ",");

/** 見るフォルダの状態。 */
export function folderText({ state, found }: SoundFolder): string {
  if (state === "unscanned") return "まだ調べていない";
  const sounds = `${countText(found?.sounds ?? 0)} 個`;
  return state === "missing" ? `読めない (前に調べた ${sounds})` : sounds;
}

/** 読めなかった理由のうち、することが分かっているもの。 */
const REFUSED: Readonly<Partial<Record<DiskRefusal, string>>> = {
  not_allowed: "を読む許可がありません。システム設定の「プライバシーとセキュリティ」で許してから、調べ直してください",
  gone: "が見つかりません。つないでから、調べ直してください",
  forbidden: "を読む許可がありません。フォルダのアクセス権を変えてから、調べ直してください",
};

const reasonOf = ({ why }: SoundFolder) => (why === undefined ? undefined : REFUSED[why]);

/**
 * 最後に調べたとき読めなかったフォルダと、すること。同じ理由のものは 1 つにまとめる: 何個あっても、音の一覧を押し出さない
 * (どのフォルダかは、フォルダの一覧に出ている)。知らない理由は、はじめの 1 つを、アプリの言うまま出す。
 */
export function missingTexts(folders: readonly SoundFolder[]): string[] {
  const missing = folders.filter(({ state }) => state === "missing");
  return [...new Set(missing.map((folder) => reasonOf(folder)))].flatMap((known) => {
    const [first, ...others] = missing.filter((folder) => reasonOf(folder) === known);
    if (first === undefined) return [];
    const more = others.length === 0 ? "" : `ほか ${String(others.length)} 個のフォルダ`;
    return plain(`${fileName(first.path)} ${more}${known ?? `を読めません: ${first.problem ?? ""}`}`);
  });
}

/** 一覧の上に出す、いまの状態と、すること。言うことがなければ null。 */
export function guideText({ folders, index }: SoundReport, scanning: boolean): string | null {
  if (folders.length === 0)
    return "「フォルダを足す…」で、音の入ったフォルダを選んでください。中身は読むだけで、変えません";
  if (index.state === "ready") {
    if (scanning) return "調べています。いま並んでいるのは、前に調べたときのものです";
    return folders.some(({ state }) => state === "unscanned")
      ? "まだ調べていないフォルダがあります。「いま調べる」で、一覧に加わります"
      : null;
  }
  if (scanning) return "調べています。終わると、ここに並びます";
  return index.state === "missing"
    ? "まだ調べていません。「いま調べる」で、音の一覧を作ります"
    : "前に作った一覧を使えません。「いま調べる」で、作り直します";
}

/** 調べると、一覧が新しくなると分かっているか (分かっていなければ、調べ直すかは利用者しだい)。 */
export const needsScan = ({ folders, index }: SoundReport): boolean =>
  folders.length > 0 && (index.state !== "ready" || folders.some(({ state }) => state === "unscanned"));

const canList = ({ report }: SoundList): boolean => report?.index.state === "ready" && report.folders.length > 0;

/** 見つけた音を並べるか。使えない索引の答えは、並べない。 */
export const isListed = (list: SoundList): boolean => canList(list) && list.matched > 0;

/**
 * 一覧の上に出す、探したことのいまの状態。言うことがなければ null: フォルダのほうが、することを言っている ({@link guideText})。
 * 読めない・調べていないフォルダがあるうちは、音が無いとは言わずに、見つけた数だけを言う。
 */
export function foundText(list: SoundList, scanning: boolean): string | null {
  const { report, state, words, matched } = list;
  if (typeof state === "object" || (report !== null && !canList(list))) return null;
  if (state === "asking") return "読んでいます…";
  if (matched > 0) return `${countText(matched)} 個`;
  const folders = report?.folders ?? [];
  if (folders.every(({ state: seen, found }) => seen !== "scanned" && (found?.sounds ?? 0) === 0)) return null;
  if (scanning || folders.some(({ state: seen }) => seen !== "scanned")) return "0 個";
  if (isFiltered(list.filter)) return "0 個。長さ・レート・チャンネル数で絞っています";
  return words.trim() === "" ? "調べたフォルダに、音はありません" : "その言葉を含む音はありません";
}

const PROBLEMS: Readonly<Record<SoundProblem, string>> = {
  broken: "壊れている",
  unsupported: "読めない形式",
  out_of_range: "扱えない長さかレート",
  unreadable: "読めない",
  gave_up: "ヘッダーが長すぎる",
};

/** 音の長さ。10 秒までは 1/100 秒、そこからは分と秒。 */
export function lengthText(frames: number, rate: number): string {
  const seconds = frames / Math.max(rate, 1);
  if (seconds < 10) return `${seconds.toFixed(2)} s`;
  const whole = Math.floor(seconds);
  return `${String(Math.floor(whole / 60))}:${String(whole % 60).padStart(2, "0")}`;
}

/** 一覧の 1 行の高さ (px)。src/styles/library.css の .sound-row と同じ: 見えている行だけを描くので、決まっていないと、並びがずれる。 */
export const ROW_HEIGHT = 36;

/** 一覧の 1 行。 */
export interface SoundRow {
  name: string;
  /** どのフォルダの、どこか (`<見るフォルダの名前>/<その中の場所>`)。 */
  place: string;
  /** 長さか、取り込めない理由。 */
  detail: string;
  /** 取り込めないか、フォルダがいま読めない。 */
  dim: boolean;
  /** ポインターを重ねると出る、すべて。 */
  title: string;
}

export function soundRow({ path, folder, shape, problem, missing = false }: SoundEntry): SoundRow {
  const name = fileName(path);
  const inside = path.slice(folder.length, path.length - name.length - 1);
  const length = shape === undefined ? "" : lengthText(shape.frames, shape.sample_rate);
  const why = problem === undefined ? null : PROBLEMS[problem];
  const form = shape && `${length}, ${String(shape.sample_rate)} Hz, ${String(shape.channels)} ch`;
  const gone = missing ? "フォルダが、いま読めません" : undefined;
  return {
    name: plain(name),
    place: plain(`${fileName(folder)}${inside}`),
    detail: why ?? length,
    dim: why !== null || missing,
    title: [plain(path), form, why ?? undefined, gone].filter((line) => line !== undefined).join("\n"),
  };
}
