// キーの無い操作のうち、曲の途中の拍子の変化 (src/logic/keymapSong.ts の続き)。
import { pointer, screenOnly, TAB_THEN_ENTER } from "./keyPress";

/** 拍子の変化の欄にある部品への行き方。 */
const IN_PANEL = `目盛りの上の拍子の変化を開き、${TAB_THEN_ENTER}`;

export const SIGNATURES = [
  pointer(
    "song_signature_add",
    "再生位置の小節から、拍子を変える (最初の小節なら、2 小節めから)。置いた変化は、下の欄で直す",
    ["signature_change_set"],
    TAB_THEN_ENTER,
  ),
  pointer(
    "song_signature_flag",
    "目盛りの上の拍子の変化を、下の欄に開く。ドラッグで移す (⌘ で拍に合わせる)",
    ["signature_change_move"],
    `${TAB_THEN_ENTER}。移すのは、欄の「位置」に打つ`,
  ),
  pointer("song_signature_up", "途中の拍子の分子を 1 上げる", ["signature_change_set"], IN_PANEL),
  pointer("song_signature_down", "途中の拍子の分子を 1 下げる", ["signature_change_set"], IN_PANEL),
  pointer("song_signature_remove", "拍子の変化を消す", ["signature_change_remove"], IN_PANEL),
  screenOnly("song_signature_close", "拍子の変化の欄を閉じる", "欄を閉じるだけで、中身は変えない"),
] as const;
