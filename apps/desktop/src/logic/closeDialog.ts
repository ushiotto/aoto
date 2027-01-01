// 窓を閉じる手順 (src/logic/close.ts) の、いまの段で出すダイアログの中身。React に依存しない。
import { fileName } from "./cli";
import { CLOSE_WAIT_MS, type CloseChoice, type CloseState } from "./close";
import type { OperationId } from "./keymap";
import type { Tally } from "./outbox";

/** ダイアログのボタン。 */
export interface DialogButton<C extends string> {
  choice: C;
  label: string;
  /** 現れたときにフォーカスを置くボタン (Enter で押せる)。 */
  primary: boolean;
  /** ほかのボタンから離して、左の端に置くか (前の段で押したボタンと、同じ場所に出さない)。 */
  apart?: boolean;
}

/** ダイアログに出すもの。 */
export interface DialogView<C extends string> {
  title: string;
  lines: string[];
  /** 直前の依頼が通らなかった理由。 */
  error: string | null;
  buttons: DialogButton<C>[];
  /** Escape で選ぶもの。ボタンが無いあいだ (答えを待っている) は、無い。 */
  escape: C | null;
}

/** ダイアログで選べることが、それぞれキーの登録簿のどの操作か。 */
export type DialogOperations<C extends string> = Readonly<Record<C, OperationId>>;

/** どのボタンが、キーの登録簿のどの操作か。 */
export const CLOSE_OPERATIONS: DialogOperations<CloseChoice> = {
  save: "close_save",
  discard: "close_discard",
  proceed: "close_proceed",
  wait: "close_wait",
  cancel: "cancel",
};

const CANCEL: DialogButton<CloseChoice> = { choice: "cancel", label: "閉じない", primary: false };

/** 保存が長びいているとき。 */
const LATE: DialogView<CloseChoice> = {
  title: "まだ保存しています…",
  lines: [
    "保存先のディスクが、答えないのかもしれません。保存できたら閉じます。",
    "閉じるのをやめても、保存は続きます。「Save As」で、別の場所に保存できます。",
  ],
  error: null,
  buttons: [{ ...CANCEL, primary: true }],
  escape: "cancel",
};

/** 通らなかった操作の数。断られたものと、答えが無いものを分ける (答えが無いものは、実行されたかもしれない)。 */
function lostText({ unsent, refused, unknown }: Pick<Tally, "unsent" | "refused" | "unknown">): string {
  return [
    unsent > 0 ? `${unsent} 件は送っていません。` : "",
    refused > 0 ? `${refused} 件は断られました。` : "",
    unknown > 0 ? `${unknown} 件は、答えがありません (実行されたか分かりません)。` : "",
  ].join("");
}

/** いまの段で出すダイアログ。出さなければ null。Escape は、いつも「閉じない」(ボタンがあるあいだ)。 */
export function closeDialog(state: CloseState): DialogView<CloseChoice> | null {
  switch (state.phase) {
    case "idle":
      return null;
    case "reading":
      return {
        title: "閉じてよいかを確かめています…",
        lines: [],
        error: null,
        buttons: [{ ...CANCEL, primary: true }],
        escape: "cancel",
      };
    case "aborted":
      return {
        title: "閉じていません",
        lines: ["何も捨てていません。もう 1 度閉じれば、はじめから確かめます。"],
        error: state.reason,
        buttons: [{ choice: "cancel", label: "戻る", primary: true }],
        escape: "cancel",
      };
    case "waiting":
      return {
        title: "閉じる前に、送った操作が終わるのを待っています",
        lines: [`残り ${state.pending} 件。終わったら閉じます (保存していない変更があれば、尋ねます)。`],
        error: null,
        buttons: [{ ...CANCEL, primary: true }],
        escape: "cancel",
      };
    case "unfinished":
      return state.cause === "timeout"
        ? {
            title: "操作が終わらないので、閉じていません",
            lines: [
              `${CLOSE_WAIT_MS / 1000} 秒待ちましたが、${state.pending} 件の操作が終わっていません。`,
              "何も捨てていません。",
            ],
            error: null,
            buttons: [{ choice: "wait", label: "もう一度待つ", primary: true }, CANCEL],
            escape: "cancel",
          }
        : {
            title: "通らなかった操作があるので、閉じていません",
            lines: [`閉じる前に待っていた操作のうち、${lostText(state)}`, "理由は、下の帯に出ています。"],
            error: null,
            buttons: [
              { ...CANCEL, primary: true },
              { choice: "proceed", label: "それでも閉じる", primary: false },
            ],
            escape: "cancel",
          };
    case "confirm":
      // 保存していない変更は無い: 並べられなかった演奏のことだけを言う。
      if (!state.dirty)
        return {
          title: "録ったものが、文書に入っていません",
          lines: ["ほかに、保存していない変更はありません。"],
          error: state.error,
          buttons: [
            { ...CANCEL, primary: true },
            { choice: "proceed", label: "それでも閉じる", primary: false },
          ],
          escape: "cancel",
        };
      return {
        title: "保存していない変更があります",
        lines: [
          state.path === null
            ? "このプロジェクトは、まだファイルに保存していません。"
            : `${fileName(state.path)} に、保存していない変更があります。`,
        ],
        error: state.error,
        buttons: [
          { choice: "save", label: state.path === null ? "保存先を選んで保存" : "保存", primary: true },
          { choice: "discard", label: "保存しない", primary: false },
          { choice: "cancel", label: "キャンセル", primary: false },
        ],
        escape: "cancel",
      };
    case "working":
      if (state.late === true) return LATE;
      return {
        title: state.doing === "saving" ? "保存しています…" : "閉じています…",
        lines: [],
        error: null,
        buttons: [],
        escape: null,
      };
    case "closed":
      return { title: "閉じています…", lines: [], error: null, buttons: [], escape: null };
    default:
      return state satisfies never;
  }
}
