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
    shows: "ループの範囲を曲から抜こうとして、もう 1 度押すのを待っているところ: どの行も、失うところは斜線",
    script: "song",
    opens: "Song",
    song: { keys: ["ArrowDown", "Meta+Shift+Backspace"] },
  },
  {
    name: "song-lane-empty",
    shows: "曲の時間の線: まだ線の無い値",
    script: "song",
    opens: "Song",
    song: { keys: ["ArrowDown", "ArrowDown", "a"] },
  },
  {
    name: "song-lane-return",
    shows: "曲の時間の線: 手で上書きした値。「線に戻す」で、また線が動かす",
    script: "song_lines",
    opens: "Song",
    song: { keys: ["ArrowDown", "a"] },
  },
  {
    name: "song-lane-panel",
    shows:
      "曲の時間の線の欄: 行の無いマスターの、マクロの線。先の 1 つは自分の線のほうが先なので、そう言う。マスターのデバイスチェーンを、右に開いてある",
    script: "song_lines_master",
    opens: "Song",
    song: { keys: ["ArrowDown", "a"], track: "Master", value: "● ラック 1 Bloom", panel: true },
  },
  {
    name: "song-lane-drag",
    shows: "曲の時間の線: 点を引いているところ",
    script: "song_lines",
    opens: "Song",
    song: { keys: ["ArrowDown", "ArrowDown", "a"], line: { from: [0.375, 0.13], by: [0.0625, 0.4] } },
  },
  {
    name: "song-pull",
    shows:
      "曲を拡大し (上の全体の帯に、見ているところの枠)、目盛りで、ループの範囲を引いているところ (ループは切れているので、薄い)。音の配置には、両端のフェードの坂。拍子の変わるところには旗 (狭いところは印だけ) が立ち、1 つを下の欄に開いている",
    script: "song_long",
    opens: "Song",
    song: { keys: ["+", "PageUp"], from: 0.8, to: 0.35, flag: "小節 101 から 7/8" },
  },
];
