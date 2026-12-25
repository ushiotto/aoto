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

/** 消す前の確認の言葉。`members` は、一緒に消えるトラックの数。 */
export function removeAsk(name: string, members: number): { text: string; label: string; title: string } {
  if (members === 0) {
    return { text: "Remove?", label: `${name} を消しますか`, title: "このトラックを消す (Undo で戻せる)" };
  }
  return {
    text: `Remove with ${members}?`,
    label: `${name} と、中の ${members} 本を消しますか`,
    title: `このグループを、中の ${members} 本ごと消す (Undo で戻せる)`,
  };
}
