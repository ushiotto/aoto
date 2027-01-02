// 曲の画面のキーとボタン (src/logic/keymap.ts の表の一部)。どの画面を開いているか・どこを見ているかは、画面だけのもの。
// 再生位置とループと、曲に戻すことだけが、依頼になる。
import { cmd, key, option, shiftCmd, type Operation, type Produces } from "./keyPress";
import { pointer, TAB_THEN_ENTER } from "./keyRow";
import { turns } from "./keyTurns";
import { SIGHT_KEYS, SIGHTS } from "./keymapSight";
import { SIGNATURES } from "./keymapSignature";
import { TEMPOS } from "./keymapTempo";
import type { LocalOp } from "./localOp";
import { local } from "./localOps";

const PAGE = "どの画面を開いているかは、画面だけの状態";

const pick = (op: LocalOp): Produces => ({
  kind: "ui",
  reason: "選択は画面だけの状態 (CLI は、配置を番号か clip:<id> で直に指す)",
  build: local(op),
});

const ON_SONG = "曲の画面にフォーカスを置いて押す";

export const SONG_KEYS = [
  {
    id: "page_session",
    label: "セッションの画面を開く",
    chords: [cmd("1")],
    areas: ["global"],
    repeat: false,
    produces: { kind: "ui", reason: PAGE, build: () => ({ type: "page", song: false }) },
  },
  {
    id: "page_song",
    label: "曲の画面を開く",
    chords: [cmd("2")],
    areas: ["global"],
    repeat: false,
    produces: { kind: "ui", reason: PAGE, build: () => ({ type: "page", song: true }) },
  },
  ...SIGHT_KEYS,
  ...turns("song_pick", { areas: ["song"] }, [
    { way: "left", label: "前の配置を選ぶ (Enter で中身の欄へ、Escape でやめる)", produces: pick("pick_back") },
    { way: "right", label: "次の配置を選ぶ", produces: pick("pick_next") },
    { way: "up", label: "上のトラックの配置を選ぶ", produces: pick("pick_up") },
    { way: "down", label: "下のトラックの配置を選ぶ", produces: pick("pick_down") },
  ]),
  {
    id: "song_line_back",
    label: "再生位置を、前の目盛りの線へ移す",
    chords: [key(",")],
    areas: ["song"],
    repeat: true,
    produces: { kind: "pointer", commands: ["transport_seek"], how: ON_SONG, build: local("line_back") },
  },
  {
    id: "song_line_next",
    label: "再生位置を、次の目盛りの線へ移す",
    chords: [key(".")],
    areas: ["song"],
    repeat: true,
    produces: { kind: "pointer", commands: ["transport_seek"], how: ON_SONG, build: local("line_next") },
  },
  {
    id: "song_line",
    label:
      "曲の時間の線の欄を、クリップの欄と入れ替えて開く・閉じる (配置で Enter かダブルクリックなら、クリップの欄に戻る。線の欄で Escape なら、開いたまま曲へ。エンベロープの欄からは、曲の画面で)",
    chords: [key("a")],
    areas: ["song", "line", "lane"],
    repeat: false,
    produces: {
      kind: "ui",
      reason: "どの線を見ているかは、画面だけの状態 (CLI は、線を track と先で直に指す)",
      build: local("toggle_line"),
    },
  },
  {
    id: "song_time_insert",
    label: "ループの範囲と同じ長さの時間を、その頭に入れる (すべてのトラックの、後ろの配置と線が動く)",
    chords: [cmd("i")],
    areas: ["song"],
    repeat: false,
    produces: { kind: "pointer", commands: ["arrange_insert_time"], how: ON_SONG, build: local("time_insert") },
  },
  {
    id: "song_time_remove",
    label:
      "ループの範囲を曲から抜いて、すべてのトラックの後ろを詰める (消すものがあれば、見せるだけ。もう 1 度押すと決まる)",
    chords: [shiftCmd("Backspace"), shiftCmd("Delete")],
    areas: ["song"],
    repeat: false,
    produces: { kind: "pointer", commands: ["arrange_delete_time"], how: ON_SONG, build: local("time_remove") },
  },
  {
    id: "return_at_once",
    label: "境界を待たずに、曲に戻す",
    chords: [option("Enter")],
    areas: ["song"],
    repeat: false,
    produces: {
      kind: "pointer",
      commands: ["arrange_return"],
      how: "曲に戻すボタンへ Tab で移って押す",
      build: local("at_once"),
    },
  },
] as const satisfies readonly Operation[];

/** キーのない行。 */
export const SONGS = [
  ...SIGHTS,
  pointer(
    "song_seek",
    "再生位置を移す (曲の目盛りを押す。⌘ を押していれば、いちばん近い拍へ)",
    ["transport_seek"],
    "曲の画面で {song_line_back} か {song_line_next} (前・次の線)",
  ),
  pointer(
    "song_loop",
    "ループの範囲を決める (曲の目盛りか、範囲の端をドラッグ。入・切は LOOP)",
    ["loop_set"],
    "トランスポートの、ループの範囲の欄に打つ",
  ),
  ...SIGNATURES,
  ...TEMPOS,
  pointer(
    "track_return",
    "トラックを曲に戻す (⌥ を押しながらなら、境界を待たない)",
    ["arrange_return"],
    TAB_THEN_ENTER,
  ),
  pointer(
    "song_return",
    "すべてのトラックを曲に戻す (⌥ を押しながらなら、境界を待たない)",
    ["arrange_return"],
    TAB_THEN_ENTER,
  ),
  pointer("scene_to_song", "シーンを、曲の終わりに置く", ["arrange_scene"], TAB_THEN_ENTER),
  pointer(
    "placement_offset",
    "開いている曲の配置で、中身の何拍めから鳴らすかを決める",
    ["arrange_offset"],
    "Tab で欄へ移って打つ",
  ),
  pointer(
    "placement_fade",
    "曲の音の配置の、両端のフェードの長さを決める (配置の上の角を引く。⌘ で拍に合わせる。下の欄に打ってもよい)",
    ["arrange_fade"],
    "配置を選んで、{placement_fade_in_left} と {placement_fade_in_right} (終わりは {placement_fade_out_left} と {placement_fade_out_right})。Tab で欄へ移って打ってもよい",
  ),
  pointer(
    "placement_move",
    "曲に置いたものを、ドラッグで動かす (⌥ なら写す。いくつも選んでいれば、その全部)。端なら、縮める・延ばす (⌘ で拍に合わせる。切られるところは、離す前に斜線で見える)",
    ["arrange_move", "arrange_trim", "placements_move", "placements_copy"],
    "配置を選んで、{placement_step_left} {placement_step_right} {placement_step_up} {placement_step_down} (始まりは {placement_start_left} と {placement_start_right}、終わりは {placement_end_left} と {placement_end_right})。写すのは {placement_duplicate}",
  ),
] as const satisfies readonly Operation[];
