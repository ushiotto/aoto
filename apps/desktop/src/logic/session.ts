// 画面全体の状態と、その移り変わり。React にも Tauri にも依存しない。
import type { FileRequest } from "../api";
import type { ClipId, Command, Ref, Request, Runtime, Track, TrackId, View } from "../types";
import { requestToCli } from "./cli";

/** クリップの位置 (番号は 1 始まり)。 */
export interface ClipAt {
  track: number;
  scene: number;
}

/** 画面下部に出す、最後に実行した操作。 */
export interface LastRun {
  line: string;
  /** CLI など画面の外から実行された */
  external?: boolean;
  error?: string;
}

export interface SessionState {
  view: View | null;
  last: LastRun;
  /** ピアノロールで開いているクリップ。画面だけの状態。 */
  selected: ClipAt | null;
}

export const INITIAL_SESSION: SessionState = {
  view: null,
  last: { line: requestToCli({ op: "show" }) },
  selected: null,
};

export type SessionEvent =
  | { kind: "loaded"; view: View }
  | { kind: "ran"; line: string; command: Command; view: View }
  | { kind: "failed"; line: string; error: string }
  | { kind: "external"; view: View; request: Request }
  | { kind: "file_done"; view: View; request: FileRequest }
  | { kind: "selected"; at: ClipAt };

/** 別のプロジェクトに替わる操作か。替わったら、開いていたクリップは閉じる。 */
const replacesProject = (request: Request) => request.op === "new" || request.op === "open";

/** selector が指すトラックの番号 (1 始まり)。ID は `tracks` の並びから探す。見つからなければ null。 */
function trackNumber(ref: Ref<TrackId>, tracks: readonly Track[]): number | null {
  if (typeof ref === "number") return ref;
  const index = tracks.findIndex((track) => track.id === ref.id);
  return index === -1 ? null : index + 1;
}

/**
 * Command が通ったあと、開いているクリップがどこにあるか。`before` は Command が通る前のトラックの並び。
 * トラックを消すと、その後ろのトラックの番号が 1 つずつ詰まる。消したトラックのクリップは閉じる。
 * どのトラックが消えたか分からないときも閉じる (別のトラックのクリップを編集しないため)。
 */
export function selectionAfter(selected: ClipAt | null, command: Command, before: readonly Track[]): ClipAt | null {
  if (selected === null || command.type !== "track_remove") return selected;
  const removed = trackNumber(command.track, before);
  if (removed === null || selected.track === removed) return null;
  return selected.track > removed ? { ...selected, track: selected.track - 1 } : selected;
}

/** 画面の外からの依頼のあと、開いているクリップがどこにあるか。 */
function selectionAfterRequest(selected: ClipAt | null, request: Request, before: readonly Track[]): ClipAt | null {
  if (replacesProject(request)) return null;
  if (request.op === "dispatch") return selectionAfter(selected, request.command, before);
  // バッチの途中でトラックが消えると、そのあとの番号がどれを指すかは、ここからは分からない。消えるなら閉じる。
  if (request.op === "batch" && request.commands.some((command) => command.type === "track_remove")) return null;
  return selected;
}

/** いま画面にあるトラックの並び。 */
const tracksOf = (state: SessionState): readonly Track[] => state.view?.project.tracks ?? [];

export function sessionReducer(state: SessionState, event: SessionEvent): SessionState {
  switch (event.kind) {
    case "loaded":
      return { ...state, view: event.view };
    case "ran":
      return {
        view: event.view,
        last: { line: event.line },
        selected: selectionAfter(state.selected, event.command, tracksOf(state)),
      };
    case "failed":
      return { ...state, last: { line: event.line, error: event.error } };
    case "external":
      return {
        view: event.view,
        last: { line: requestToCli(event.request), external: true },
        selected: selectionAfterRequest(state.selected, event.request, tracksOf(state)),
      };
    case "file_done":
      return {
        view: event.view,
        last: { line: requestToCli(event.request) },
        selected: event.request.op === "save" ? state.selected : null,
      };
    case "selected":
      return { ...state, selected: event.at };
    default:
      return event satisfies never;
  }
}

/** 画面下部の右端に出す結果。 */
export function statusText(last: LastRun): string {
  return last.error ?? (last.external === true ? "ok · CLI から" : "ok");
}

/** トラックが鳴らしているクリップの ID。止まっていれば null。再生の状態はプロジェクトの外 (`view.runtime`) にある。 */
export function playingClip(runtime: Runtime, track: Track): ClipId | null {
  return runtime.playing.find((entry) => entry.track === track.id)?.clip ?? null;
}

/**
 * クリップのスロットをクリックしたときの操作。`playing` は、そのトラックが鳴らしているクリップ ({@link playingClip})。
 * クリップがあれば再生して開く。空なら再生中のトラックを止め、止まっていれば新しいクリップを作って開く。
 */
export function clipClick(track: Track, at: ClipAt, playing: ClipId | null): { command: Command; select: boolean } {
  if (track.clips[at.scene - 1]) return { command: { type: "clip_launch", ...at }, select: true };
  if (playing !== null) return { command: { type: "track_stop", track: at.track }, select: false };
  return { command: { type: "clip_set", ...at, name: `Clip ${at.scene}` }, select: true };
}

export type FileAction = "new" | "open" | "save" | "save_as";

interface KeyPress {
  key: string;
  metaKey: boolean;
  altKey: boolean;
  ctrlKey: boolean;
  shiftKey: boolean;
}

/** ⌘S = 保存、⇧⌘S = 別名で保存、⌘O = 開く。それ以外は null。 */
export function fileShortcut(e: KeyPress): FileAction | null {
  if (!e.metaKey || e.altKey || e.ctrlKey) return null;
  const key = e.key.toLowerCase();
  if (key === "s") return e.shiftKey ? "save_as" : "save";
  if (key === "o" && !e.shiftKey) return "open";
  return null;
}

/** ファイル操作の途中で人に尋ねること。 */
export interface FilePrompts {
  confirmDiscard: () => Promise<boolean>;
  pickFileToOpen: () => Promise<string | null>;
  pickFileToSave: (current: string | null) => Promise<string | null>;
}

/**
 * ファイル操作を、アプリに送る依頼にする。途中でやめたら null。
 * 保存していない変更があるときに新規・開くをするなら、先に捨ててよいか確かめる。
 */
export async function fileRequestFor(
  action: FileAction,
  current: View,
  prompts: FilePrompts,
): Promise<FileRequest | null> {
  if ((action === "new" || action === "open") && current.dirty && !(await prompts.confirmDiscard())) return null;
  if (action === "new") return { op: "new" };
  if (action === "open") {
    const path = await prompts.pickFileToOpen();
    return path === null ? null : { op: "open", path };
  }
  if (action === "save" && current.path !== null) return { op: "save", path: null };
  // 保存ダイアログは、選んだ場所にファイルがあれば、置き換えてよいかを確かめている。だから「それでも上書きする」で送る。
  const path = await prompts.pickFileToSave(current.path);
  return path === null ? null : { op: "save", path, overwrite: true };
}
