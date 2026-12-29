// トラックの見出しでの操作 (名前の書き換え、複製、削除。並べ替えは src/logic/trackDrag.ts)。DOM に依存しない。
import type { Track, TrackId } from "../types";
import type { Confirmed, ScreenCommand } from "./action";

/** 見出しの状態: ふだん / 名前を書き換え中 / 消してよいか確認中。 */
export type HeadMode = "idle" | "renaming" | Asking;

/** 消してよいかの確認。`members` は、何を一緒に消すと尋ねているか (src/logic/routing.ts の `keyOf`。null なら、いまの中身で尋ね直す)。 */
export interface Asking {
  members: string | null;
  /** 尋ねているあいだ、または答えてから送るまでに中身が変わって、尋ね直しているか。 */
  again: boolean;
}

/** 中身が `members` のいま、見出しに出す状態。尋ねていた中身と違えば、尋ね直す。 */
export function askingNow(mode: HeadMode, members: string): HeadMode {
  if (typeof mode === "string" || mode.members === members) return mode;
  return { members, again: true };
}

/**
 * 入力された名前でトラックの名前を変える Command。前後の空白は落とす。トラックは ID で指す。
 * 空の名前と、いまと同じ名前は送らない (null)。
 */
export function renameTrack(track: Track, typed: string): ScreenCommand | null {
  const name = typed.trim();
  if (name === "" || name === track.name) return null;
  return { type: "track_rename", track: { id: track.id }, name };
}

/** すぐ右に、中身ごと複製する。 */
export const duplicateTrack = (id: TrackId): ScreenCommand => ({ type: "track_duplicate", track: { id } });

/** すぐ左 (`-1`)・右 (`1`) のトラック。無ければ null。 */
export const trackBeside = (tracks: readonly Track[], id: TrackId, by: 1 | -1): TrackId | null =>
  tracks[tracks.findIndex((track) => track.id === id) + by]?.id ?? null;

/** 確かめたトラックを消す。一緒に消える中身が変わっていたら、消さずに `changed` を呼ぶ。 */
export const removeTrack = (track: Track, changed: () => void): Confirmed => ({
  confirmed: { type: "track_remove", track: { id: track.id } },
  changed,
});

/** 消す前の確認の言葉。`inside` は、一緒に消えるトラックの名前。`again` なら、中身が変わったので尋ね直している。 */
export function removeAsk(
  name: string,
  inside: readonly string[],
  again: boolean,
): { text: string; label: string; title: string } {
  const changed = again ? "中身が変わりました。" : "";
  const count = inside.length;
  if (count === 0) {
    return {
      text: again ? "Now with 0?" : "Remove?",
      label: `${changed}${name} を消しますか`,
      title: "このトラックを消す (Undo で戻せる)",
    };
  }
  return {
    text: `${again ? "Now" : "Remove"} with ${count}?`,
    label: `${changed}${name} と、中の ${count} 本を消しますか`,
    title: `このグループを、中の ${count} 本 (${inside.join("、")}) ごと消す (Undo で戻せる)`,
  };
}
