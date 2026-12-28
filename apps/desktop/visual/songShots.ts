// 曲の画面を撮る状態。一覧 (visual/shots.ts) に並ぶ。
import type { Shot } from "./shots";

export const SONG_SHOTS: Shot[] = [
  {
    name: "song",
    shows: "曲の画面: ループの範囲、起動したクリップから次の小節で曲に戻る Lead、止めてあるトラック、収まらない名前",
    script: "song",
    opens: "Song",
    seen: { ".song-row": 6 },
  },
  { name: "song-empty", shows: "曲の画面: まだ何も置いていない", script: "demo", opens: "Song" },
  {
    name: "song-long",
    shows: "曲の画面の全体: 1 つの長い配置 (枠)、続いている 200 個とすき間のある 100 個の短い配置 (低い帯)",
    script: "song_long",
    opens: "Song",
  },
];
