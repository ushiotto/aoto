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
  {
    name: "song-open",
    shows: "曲の配置を選び、下に中身が開いたところ (起動の設定は無い)",
    script: "song",
    opens: "Song",
    song: { keys: ["ArrowDown", "ArrowDown", "ArrowRight"] },
  },
  {
    name: "song-move",
    shows: "曲の配置を、別のトラックへ引いているところ: もとは薄く、行き先は枠、切られるところは斜線。言葉は行の下",
    script: "song",
    opens: "Song",
    song: { move: "Sub", by: 0.3125, rows: 1 },
  },
  {
    name: "song-several",
    shows: "曲の配置をすべて選び、1 つを引いて、まとめて動かしているところ: 行き先はどの行にも枠、右下に数",
    script: "song",
    opens: "Song",
    song: { keys: ["Meta+a"], move: "Sub", by: 0.125, rows: 0 },
  },
  {
    name: "song-wait",
    shows: "選んだ曲の配置を、キーで複製しようとして、もう 1 度押すのを待っているところ: 切られるところは斜線",
    script: "song",
    opens: "Song",
    song: { keys: ["ArrowDown", "Meta+d"] },
  },
  {
    name: "song-pull",
    shows: "曲の目盛りで、ループの範囲を引いているところ (ループは切れているので、薄い)",
    script: "song_long",
    opens: "Song",
    song: { from: 0.7, to: 0.3 },
  },
];
