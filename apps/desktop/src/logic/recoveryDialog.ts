// 前の起動が残した作業 (src/logic/recovery.ts) の、いまの段で出すダイアログの中身。React に依存しない。
import type { DocumentId, Recoverable, View } from "../types";
import { formatBytes } from "./bytes";
import { fileName } from "./cli";
import type { DialogView } from "./closeDialog";
import { noteNotes, performanceNotes } from "./recoveredPerformance";
import { diskText } from "./refusals/appFile";
import { shelfOf, type EntryChoice, type RecoveryChoice, type RecoveryState } from "./recovery";

const two = (part: number): string => String(part).padStart(2, "0");

/** 時刻 (1970-01-01 UTC からのミリ秒) を、この計算機の時刻で (`2026-12-25 14:03`)。 */
export function formatWhen(ms: number): string {
  const at = new Date(ms);
  const day = [at.getFullYear(), two(at.getMonth() + 1), two(at.getDate())].join("-");
  return `${day} ${two(at.getHours())}:${two(at.getMinutes())}`;
}

/** 作業の名前: ファイル名か、まだ保存していなかったこと。 */
const nameOf = (entry: Pick<Recoverable, "path" | "problem">): string => {
  if (entry.path !== null) return fileName(entry.path);
  return entry.problem === undefined ? "保存していなかったプロジェクト" : "読めない記録";
};

/** 一覧の 1 行。 */
export interface EntryRow {
  journal: DocumentId;
  name: string;
  /** ファイルの場所 (全体)。無ければ、記録の名前。 */
  place: string;
  /** いつ・いくつ・どれだけ。 */
  detail: string;
  /** 取り戻せない理由。 */
  problem: string | null;
  buttons: { choice: EntryChoice; label: string; name: string }[];
}

/** 編集の数。記録は途中から始め直すことがあるので、数は下限。大きい記録は、アプリが数えていない。 */
function editsText(edits: NonNullable<Recoverable["edits"]>): string {
  return edits.kind === "at_least" ? `編集 ${edits.count} 件以上` : "編集の数は不明 (大きいので数えていません)";
}

function rowOf(entry: Recoverable): EntryRow {
  const name = nameOf(entry);
  const facts = [
    entry.current && entry.path !== null ? "いま開いているファイル" : null,
    entry.modified_ms === undefined ? null : `最後の編集 ${formatWhen(entry.modified_ms)}`,
    entry.edits === undefined ? null : editsText(entry.edits),
    formatBytes(entry.bytes),
  ];
  return {
    journal: entry.journal,
    name,
    place: entry.path ?? entry.journal,
    detail: facts.filter((fact) => fact !== null).join(" · "),
    problem: entry.problem ?? null,
    buttons: [
      // 読めない記録は、取り戻せない (捨てることはできる)。
      ...(entry.problem === undefined
        ? [{ choice: "recover", label: "取り戻す", name: `${name} の作業を取り戻す` } as const]
        : []),
      { choice: "discard", label: "捨てる…", name: `${name} の作業を捨てる` },
    ],
  };
}

/** 復旧のダイアログに出すもの: ふつうの中身に、一覧の行を足したもの。 */
export interface RecoveryDialogView extends DialogView<RecoveryChoice> {
  rows: EntryRow[];
}

const FORCE_NOTE =
  "取り戻しても、ディスクのファイルは変わりません。次に保存するとき、いまの版を置き換えるかを尋ねます。";
const LOSES_CURRENT = "いまの画面の、保存していない編集は失われます。元には戻せません。";
const WORKING = {
  reading: "いまの状態を確かめています…",
  recovering: "取り戻しています…",
  discarding: "捨てています…",
} as const;

const aboutEntry = (entry: Recoverable): string => {
  const { place, detail } = rowOf(entry);
  return `${place} (${detail})`;
};

/** 確かめる段のダイアログ。既定 (Enter) は、何も失わない「戻る」。 */
const confirming = (title: string, lines: string[], choice: RecoveryChoice, label: string): RecoveryDialogView => ({
  title,
  lines,
  error: null,
  rows: [],
  buttons: [
    { choice: "back", label: "戻る", primary: true },
    { choice, label, primary: false },
  ],
  escape: "back",
});

/** ファイルが違うか、見られない作業を、それでも取り戻すか。 */
function mismatching({ entry, seen, unread }: Extract<RecoveryState, { phase: "mismatch" }>): RecoveryDialogView {
  const file = entry.path ?? entry.journal;
  const choice = seen.dirty ? "recover_mismatch" : "recover_force";
  if (unread === null)
    return confirming(
      "ファイルの中身が、作業を始めたときと違います",
      [`${file} は、この作業を始めたあとで書き換えられたか、消えています。`, FORCE_NOTE],
      choice,
      seen.dirty ? "ファイルが違っても取り戻す…" : "それでも取り戻す",
    );
  return confirming(
    "作業を始めたファイルを、見られません",
    [`${file}: ${diskText(unread)}。`, "ファイルを見ずに取り戻せます。取り戻したら、別の場所に保存してください。"],
    choice,
    seen.dirty ? "見ずに取り戻す…" : "それでも取り戻す",
  );
}

/**
 * いまの段で出すダイアログ。出さなければ null。Escape は、いつも、何も失わないもの。
 * `unprotected` は、保存していない編集がいま書き留められていないなら、その文 (残っている作業を片づければ戻ることがある)。
 */
export function recoveryDialog(state: RecoveryState, unprotected: string | null = null): RecoveryDialogView | null {
  switch (state.phase) {
    case "idle":
      return null;
    case "list":
      return {
        title: "前の起動の、保存していない作業があります",
        lines: [
          `${state.shelf.entries.length} 件、合計 ${formatBytes(state.shelf.bytes)}。取り戻すか捨てるまで、消えません。`,
          ...(unprotected === null ? [] : [unprotected]),
        ],
        error: state.error,
        rows: state.shelf.entries.map((entry) => rowOf(entry)),
        buttons: [{ choice: "later", label: "あとで", primary: true }],
        escape: "later",
      };
    case "unsaved":
      return confirming(
        "いまの編集を捨てて、取り戻しますか?",
        [`取り戻す作業: ${aboutEntry(state.entry)}`, LOSES_CURRENT],
        "recover_anyway",
        "いまの編集を捨てて取り戻す",
      );
    case "mismatch":
      return mismatching(state);
    case "force":
      return confirming(
        state.unread === null
          ? "いまの編集を捨てて、ファイルと合わない作業を取り戻しますか?"
          : "いまの編集を捨てて、ファイルを見ずに取り戻しますか?",
        [`取り戻す作業: ${aboutEntry(state.entry)}`, LOSES_CURRENT],
        "recover_force",
        "それでも取り戻す",
      );
    case "discard":
      return confirming(
        "この作業を捨てますか?",
        [aboutEntry(state.entry), "捨てた作業は、元に戻せません。"],
        "discard_confirmed",
        "捨てる",
      );
    case "working":
      return { title: WORKING[state.doing], lines: [], error: null, rows: [], buttons: [], escape: null };
    case "recovered":
      return {
        title: "作業を取り戻しました",
        lines: [
          `${state.at.path ?? "保存していなかったプロジェクト"} を開いています。${state.at.dirty ? "まだ保存していません。" : ""}`,
          `記録 ${state.work.journal} から、編集 ${state.work.entries + 1} 件以上を戻しました。`,
          ...performanceNotes(state.work, state.at),
          ...noteNotes(state.work, state.at),
          ...(state.work.dropped_last_entry
            ? ["記録の最後の 1 行が書きかけだったので、落ちる直前の編集 1 つは、戻っていないかもしれません。"]
            : []),
        ],
        error: null,
        rows: [],
        buttons: [{ choice: "done", label: "閉じる", primary: true }],
        escape: "done",
      };
    default:
      return state satisfies never;
  }
}

/** 下の帯の、残っている作業のしるし。無ければ null。 */
export function recoveryMark(view: View | null): string | null {
  const count = view === null ? 0 : shelfOf(view).entries.length;
  return count === 0 ? null : `未保存の作業 ${count} 件`;
}
