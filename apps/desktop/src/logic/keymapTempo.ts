// キーの無い操作のうち、曲の途中のテンポの変化 (src/logic/keymapSong.ts の続き)。
import { pointer, screenOnly, TAB_THEN_ENTER } from "./keyPress";

/** テンポの変化の欄にある部品への行き方。 */
const IN_PANEL = `目盛りの上のテンポの変化を開き、${TAB_THEN_ENTER}`;

export const TEMPOS = [
  pointer(
    "song_tempo_add",
    "再生位置の小節から、テンポを変える (最初の小節なら、2 小節めから)。置いた変化は、下の欄で直す",
    ["tempo_change_set"],
    TAB_THEN_ENTER,
  ),
  pointer(
    "song_tempo_flag",
    "目盛りの上のテンポの変化を、下の欄に開く。ドラッグで移す (⌘ で拍に合わせる)",
    ["tempo_change_move"],
    `${TAB_THEN_ENTER}。移すのは、欄の「位置」に打つ`,
  ),
  pointer("song_tempo_up", "途中のテンポを 1 BPM 上げる", ["tempo_change_set"], IN_PANEL),
  pointer("song_tempo_down", "途中のテンポを 1 BPM 下げる", ["tempo_change_set"], IN_PANEL),
  pointer("song_tempo_remove", "テンポの変化を消す", ["tempo_change_remove"], IN_PANEL),
  screenOnly("song_tempo_close", "テンポの変化の欄を閉じる", "欄を閉じるだけで、中身は変えない"),
] as const;
