// ピアノロールのノートのキー (src/logic/keymap.ts の表の一部)。
import type { NoteTransform } from "../types";
import { ARROWS, cmd, DELETE, key, pointer, POINTER_ONLY, screenOnly, shift, type Operation } from "./keyPress";
import { local } from "./localOps";
import { copyNotes, cutNotes, deleteNotes, duplicateNotes, louderNotes, nudgeNotes, pasteNotes } from "./noteKeys";
import { quantizeNotes } from "./quantizeNotes";
import { transformNotes } from "./transformNotes";

/** ノートの形を変えるキー。どれも `notes_transform` 1 つを出す。 */
const transform = <Id extends string>(id: Id, label: string, name: string, how: NoteTransform) =>
  ({
    id,
    label,
    chords: [key(name)],
    areas: ["roll", "velocity"],
    repeat: false,
    produces: { kind: "actions", commands: ["notes_transform"], build: transformNotes(how) },
  }) as const satisfies Operation;

export const NOTE_KEYS = [
  {
    id: "note_delete",
    label: "選んだノートを消す (選んでいないノートにフォーカスがあれば、それ)",
    chords: DELETE,
    areas: ["roll", "velocity"],
    repeat: false,
    produces: { kind: "actions", commands: ["note_remove", "notes_remove"], build: deleteNotes },
  },
  {
    id: "note_nudge",
    label: "選んだノートを動かす (←→ 16 分音符、↑↓ 半音)",
    chords: ARROWS,
    areas: ["roll"],
    repeat: true,
    produces: { kind: "actions", commands: ["note_move", "notes_move"], build: nudgeNotes(false) },
  },
  {
    id: "note_octave",
    label: "選んだノートを 1 オクターブ動かす",
    chords: [shift("ArrowUp"), shift("ArrowDown")],
    areas: ["roll"],
    repeat: true,
    produces: { kind: "actions", commands: ["note_move", "notes_move"], build: nudgeNotes(true) },
  },
  {
    id: "note_louder",
    label: "選んだノートの強さを 1 変える",
    chords: [key("ArrowUp"), key("ArrowDown")],
    areas: ["velocity"],
    repeat: true,
    produces: { kind: "actions", commands: ["note_set_velocity", "notes_velocity"], build: louderNotes(1) },
  },
  {
    id: "note_louder_ten",
    label: "選んだノートの強さを 10 変える",
    chords: [shift("ArrowUp"), shift("ArrowDown")],
    areas: ["velocity"],
    repeat: true,
    produces: { kind: "actions", commands: ["note_set_velocity", "notes_velocity"], build: louderNotes(10) },
  },
  {
    id: "note_cut",
    label: "選んだノートを切り取る",
    chords: [cmd("x")],
    areas: ["roll", "velocity"],
    repeat: false,
    produces: { kind: "actions", commands: ["note_remove", "notes_remove"], build: cutNotes },
  },
  {
    id: "note_copy",
    label: "選んだノートをコピーする",
    chords: [cmd("c")],
    areas: ["roll", "velocity"],
    repeat: false,
    produces: {
      kind: "ui",
      reason: "写したノートを持つのは、この窓だけ (CLI は、notes-copy で直に写す)",
      build: copyNotes,
    },
  },
  {
    id: "note_paste",
    label: "コピーしたノートを貼る (同じクリップなら、そのすぐ後ろ。別のクリップなら、同じ拍)",
    chords: [cmd("v")],
    areas: ["roll", "velocity"],
    repeat: false,
    produces: { kind: "actions", commands: ["notes_add"], build: pasteNotes },
  },
  {
    id: "note_duplicate",
    label: "選んだノートを、すぐ後ろに複製する",
    chords: [cmd("d")],
    areas: ["roll", "velocity"],
    repeat: false,
    produces: { kind: "actions", commands: ["notes_copy"], build: duplicateNotes },
  },
  {
    id: "note_quantize",
    label: "選んだノートを格子にそろえる (格子と量は、ピアノロールの Quant… で選んだもの)",
    chords: [cmd("u")],
    areas: ["roll", "velocity"],
    repeat: false,
    produces: { kind: "actions", commands: ["notes_quantize"], build: quantizeNotes },
  },
  transform("note_double", "選んだノートの時間を 2 倍にする (いちばん前の始まりは動かない)", "]", "double"),
  transform("note_halve", "選んだノートの時間を半分にする (いちばん前の始まりは動かない)", "[", "halve"),
  transform("note_reverse", "選んだノートの前後を逆にする (いちばん前から、いちばん後ろまでの中で)", "r", "reverse"),
  transform("note_invert", "選んだノートを上下に返す (いちばん高い音と低い音のあいだで)", "i", "invert"),
  {
    id: "note_all",
    label: "クリップのノートをすべて選ぶ",
    chords: [cmd("a")],
    areas: ["roll", "velocity"],
    repeat: false,
    produces: {
      kind: "ui",
      reason: "選んでいるノートは、画面だけの状態 (CLI は、ノートを番号か ID か all で直に指す)",
      build: local("select_all"),
    },
  },
] as const satisfies readonly Operation[];

/** キーの無い、ポインターだけのもの (src/logic/keyless.ts の表に並ぶ)。 */
export const NOTE_POINTERS = [
  screenOnly("quantize_open", "ノートをそろえる欄を開く・閉じる", "欄を開け閉めするだけで、中身は変えない"),
  screenOnly(
    "quantize_values",
    "そろえる量と、終わりもそろえるかを選ぶ",
    "そろえ方は、この窓が覚えているだけ (CLI は、notes-quantize に直に書く)",
  ),
  pointer("note_add", "ノートを置く (空いたところをダブルクリック)", ["note_add"], POINTER_ONLY),
  pointer(
    "note_drag",
    "ノートを選ぶ・動かす (Option なら写す)・長さと強さを変える・ダブルクリックで消す",
    [
      "note_move",
      "notes_move",
      "notes_copy",
      "note_set_length",
      "notes_stretch",
      "note_set_velocity",
      "notes_velocity",
      "note_remove",
    ],
    "ノートへ Tab で移り、Enter で選ぶ (⇧ で足す・外す)、矢印で動かす、{note_duplicate} で写す、{note_delete} で消す。強さは、強さの欄の棒へ Tab で移り、↑↓ で変える (⇧ で 10 ずつ)。長さは CLI",
  ),
] as const satisfies readonly Operation[];
