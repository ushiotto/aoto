// トラックの見出しでの操作 (名前の書き換えと削除)。DOM に依存しない。
import type { Track } from "../types";
import type { ScreenCommand } from "./action";

/** 見出しの状態: ふだん / 名前を書き換え中 / 消してよいか確認中。 */
export type HeadMode = "idle" | "renaming" | "confirming_remove";

/**
 * 入力された名前でトラックの名前を変える Command。前後の空白は落とす。トラックは ID で指す。
 * 空の名前と、いまと同じ名前は送らない (null)。
 */
export function renameTrack(track: Track, typed: string): ScreenCommand | null {
  const name = typed.trim();
  if (name === "" || name === track.name) return null;
  return { type: "track_rename", track: { id: track.id }, name };
}

export const removeTrack = (track: Track): ScreenCommand => ({ type: "track_remove", track: { id: track.id } });

interface KeyPress {
  key: string;
  /** 日本語入力などの変換中 */
  isComposing: boolean;
}

/** 名前の表示にフォーカスがあるとき、書き換えを始めるキーか (Enter か F2)。 */
export const startsRename = ({ key }: Pick<KeyPress, "key">): boolean => key === "Enter" || key === "F2";

/**
 * 名前の入力欄でのキー。Enter = 確定、Escape = やめる。
 * 変換中の Enter / Escape は変換の確定・取り消しなので、何もしない。
 */
export function renameKey({ key, isComposing }: KeyPress): "commit" | "cancel" | null {
  if (isComposing) return null;
  if (key === "Enter") return "commit";
  if (key === "Escape") return "cancel";
  return null;
}

/** 確認中に、やめるキーか (Escape)。 */
export const cancelsConfirm = ({ key }: Pick<KeyPress, "key">): boolean => key === "Escape";
