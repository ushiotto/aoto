// 選んでもらうダイアログの、いまの段をまとめたもの。どれも、文書が替わっても画面の状態に残る (閉じるかは、手順が決める)。
import type { Project, TrackId } from "../types";
import { slotAt, type Slot } from "./slots";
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

/** 画面の上に、うしろを操作できなくするもの (ダイアログ、ショートカットの一覧、音声ファイルの一覧、テイクの一覧、音の書き出し、トラックのバウンス、MIDI ファイルのトラック選び) が出ているか。 */
export const isModal = (state: Dialogs & Lists & { shortcuts: boolean }): boolean =>
  state.shortcuts ||
  state.assetList ||
  state.takeList ||
  state.exportOpen ||
  state.bouncing !== null ||
  state.placing !== null ||
  topDialog(state) !== null;

/** 一覧と欄の開け閉め: ショートカット、音声ファイル、テイク、音を探す欄、音の書き出し。 */
export type ListNotice = {
  [K in "shortcuts" | "assets" | "takes" | "browser" | "export"]: { kind: K; open: boolean };
}["shortcuts" | "assets" | "takes" | "browser" | "export"];

/** トラック `track` のバウンスのダイアログを開く (null なら、閉じる)。 */
export interface BounceNotice {
  kind: "bounce";
  track: TrackId | null;
}

/** MIDI ファイルのトラックを、スロット `at` に置くダイアログを開く (null なら、閉じる)。 */
export interface MidiNotice {
  kind: "midi";
  at: Slot | null;
}

/** {@link Lists} を変える知らせ。 */
type ListEvent = Exclude<ListNotice, { kind: "browser" }> | BounceNotice | MidiNotice;

/** 一覧と欄の、開いているもの。画面だけの状態。 */
export interface Lists {
  /** 音声ファイルの一覧を開いているか。画面だけの状態。別の文書に替わったら、閉じる。 */
  assetList: boolean;
  /** 録ったテイクの一覧を開いているか。画面だけの状態。文書が替わっても、開いたまま (テイクは、文書の外にある)。 */
  takeList: boolean;
  /** 音を書き出すダイアログを開いているか。画面だけの状態。別の文書に替わったら、閉じる。 */
  exportOpen: boolean;
  /** バウンスのダイアログを開いているトラック。開いていなければ null。画面だけの状態。別の文書に替わるか、トラックが消えたら、閉じる。 */
  bouncing: TrackId | null;
  /** MIDI ファイルのトラックを置くダイアログの、置くスロット。開いていなければ null。画面だけの状態。別の文書に替わるか、スロットが消えたら、閉じる。 */
  placing: Slot | null;
}

export const NO_LISTS: Lists = { assetList: false, takeList: false, exportOpen: false, bouncing: null, placing: null };

/** 一覧か欄 1 つを、開けるか閉めたところ。 */
export function toggled(event: ListEvent): Partial<Lists & Record<"shortcuts", boolean>> {
  switch (event.kind) {
    case "assets":
      return { assetList: event.open };
    case "shortcuts":
      return { shortcuts: event.open };
    case "takes":
      return { takeList: event.open };
    case "export":
      return { exportOpen: event.open };
    case "bounce":
      return { bouncing: event.track };
    case "midi":
      return { placing: event.at };
    default:
      return event satisfies never;
  }
}

type Open = Omit<Lists, "takeList">;

/** 新しい表示でも、開いておくもの。別の文書に替わったら、すべて閉じる。バウンスは、トラックが消えても、
 * MIDI ファイルは、置くスロットが消えても閉じる。 */
export const stillOpen = (state: Open, project: Project, isSame: boolean): Open => ({
  assetList: isSame && state.assetList,
  exportOpen: isSame && state.exportOpen,
  bouncing: isSame && project.tracks.some(({ id }) => id === state.bouncing) ? state.bouncing : null,
  placing: isSame && state.placing !== null && slotAt(project, state.placing) !== null ? state.placing : null,
});
