// 選んでもらうダイアログの、いまの段をまとめたもの。どれも、文書が替わっても画面の状態に残る (閉じるかは、手順が決める)。
import type { Project, TrackId } from "../types";
import { NOT_CLOSING, type CloseState } from "./close";
import { NO_CONFLICT, type ConflictState } from "./conflict";
import { NOT_RECOVERING, type RecoveryState } from "./recovery";

export interface Dialogs {
  /** 窓を閉じる手順の、いまの段 (src/logic/close.ts)。 */
  closing: CloseState;
  /** 保存の競合を選んでもらう手順の、いまの段 (src/logic/conflict.ts)。 */
  conflict: ConflictState;
  /** 前の起動が残した作業を選んでもらう手順の、いまの段 (src/logic/recovery.ts)。 */
  recovery: RecoveryState;
}

export const NO_DIALOGS: Dialogs = { closing: NOT_CLOSING, conflict: NO_CONFLICT, recovery: NOT_RECOVERING };

/** 1 度に出すのは 1 つ。閉じる途中の保存の競合は、閉じる手順のダイアログより先に出す。 */
export function topDialog({ closing, conflict, recovery }: Dialogs): keyof Dialogs | null {
  if (conflict.phase !== "idle") return "conflict";
  if (closing.phase !== "idle") return "closing";
  return recovery.phase === "idle" ? null : "recovery";
}

/** 画面の上に、うしろを操作できなくするもの (ダイアログ、ショートカットの一覧、音声ファイルの一覧、テイクの一覧、音の書き出し、トラックのバウンス) が出ているか。 */
export const isModal = (
  state: Dialogs &
    Record<"shortcuts" | "assetList" | "takeList" | "exportOpen", boolean> & { bouncing: TrackId | null },
): boolean =>
  state.shortcuts ||
  state.assetList ||
  state.takeList ||
  state.exportOpen ||
  state.bouncing !== null ||
  topDialog(state) !== null;

/** 一覧と欄の開け閉め: ショートカット、音声ファイル、テイク、音を探す欄、音の書き出し。 */
export interface ListNotice {
  kind: "shortcuts" | "assets" | "takes" | "browser" | "export";
  open: boolean;
}

/** トラック `track` のバウンスのダイアログを開く (null なら、閉じる)。 */
export interface BounceNotice {
  kind: "bounce";
  track: TrackId | null;
}

type Open = Record<"assetList" | "exportOpen", boolean> & { bouncing: TrackId | null };

/** 新しい表示でも、開いておくもの。別の文書に替わったら、すべて閉じる。バウンスのダイアログは、トラックが消えても閉じる。 */
export const stillOpen = (state: Open, { tracks }: Project, isSame: boolean): Open => ({
  assetList: isSame && state.assetList,
  exportOpen: isSame && state.exportOpen,
  bouncing: isSame && tracks.some(({ id }) => id === state.bouncing) ? state.bouncing : null,
});
