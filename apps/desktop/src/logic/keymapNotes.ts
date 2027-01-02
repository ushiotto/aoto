// ピアノロールのノートのキー (src/logic/keymap.ts の表の一部)。
import type { NoteTransform } from "../types";
import { cmd, DELETE, key, type Operation, type Produces } from "./keyPress";
import { pointer, POINTER_ONLY, screenOnly } from "./keyRow";
import { turns } from "./keyTurns";
import { local } from "./localOps";
import {
  copyNotes,
  cutNotes,
  deleteNotes,
  duplicateNotes,
  louderNotes,
  nudgeNotes,
  NUDGES,
  pasteNotes,
} from "./noteKeys";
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

const nudge = (by: keyof typeof NUDGES): Produces => ({
  kind: "actions",
  commands: ["note_move", "notes_move"],
  build: nudgeNotes(NUDGES[by]),
});
const louder = (size: number): Produces => ({
  kind: "actions",
  commands: ["note_set_velocity", "notes_velocity"],
  build: louderNotes(size),
});

export const NOTE_KEYS = [
  {
    id: "note_delete",
    label: "選んだノートを消す (選んでいないノートにフォーカスがあれば、それ)",
    chords: DELETE,
    areas: ["roll", "velocity"],
    repeat: false,
    produces: { kind: "actions", commands: ["note_remove", "notes_remove"], build: deleteNotes },
  },
  ...turns("note_nudge", { areas: ["roll"] }, [
    { way: "left", label: "選んだノートを、16 分音符だけ前へ動かす", produces: nudge("earlier") },
    { way: "right", label: "選んだノートを、16 分音符だけうしろへ動かす", produces: nudge("later") },
    { way: "up", label: "選んだノートを、半音上げる", produces: nudge("higher") },
    { way: "down", label: "選んだノートを、半音下げる", produces: nudge("lower") },
  ]),
  ...turns("note_octave", { areas: ["roll"], held: { shift: true } }, [
    { way: "up", label: "選んだノートを、1 オクターブ上げる", produces: nudge("octaveHigher") },
    { way: "down", label: "選んだノートを、1 オクターブ下げる", produces: nudge("octaveLower") },
  ]),
  ...turns("note_louder", { areas: ["velocity"] }, [
    { way: "up", label: "選んだノートを、1 だけ強くする", produces: louder(1) },
    { way: "down", label: "選んだノートを、1 だけ弱くする", produces: louder(-1) },
  ]),
  ...turns("note_louder_ten", { areas: ["velocity"], held: { shift: true } }, [
    { way: "up", label: "選んだノートを、10 だけ強くする", produces: louder(10) },
    { way: "down", label: "選んだノートを、10 だけ弱くする", produces: louder(-10) },
  ]),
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
    "ノートへ Tab で移り、Enter で選ぶ (⇧ で足す・外す)、{note_nudge_left} {note_nudge_right} {note_nudge_up} {note_nudge_down} で動かす、{note_duplicate} で写す、{note_delete} で消す。強さは、強さの欄の棒へ Tab で移り、{note_louder_up} と {note_louder_down} で変える (10 ずつは {note_louder_ten_up} と {note_louder_ten_down})。長さは CLI",
  ),
] as const satisfies readonly Operation[];
