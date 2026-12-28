// ピアノロールのノートのキー (src/logic/keymap.ts の表の一部)。
import { ARROWS, cmd, DELETE, pointer, POINTER_ONLY, shift, type Operation } from "./keyPress";
import { local } from "./localOps";
import { deleteNotes, nudgeNotes } from "./noteKeys";

export const NOTE_KEYS = [
  {
    id: "note_delete",
    label: "選んだノートを消す (選んでいないノートにフォーカスがあれば、それ)",
    chords: DELETE,
    areas: ["roll"],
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
    id: "note_all",
    label: "クリップのノートをすべて選ぶ",
    chords: [cmd("a")],
    areas: ["roll"],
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
  pointer("note_add", "ノートを置く (空いたところをダブルクリック)", ["note_add"], POINTER_ONLY),
  pointer(
    "note_drag",
    "ノートを選ぶ・動かす・長さと強さを変える・ダブルクリックで消す",
    [
      "note_move",
      "notes_move",
      "note_set_length",
      "notes_stretch",
      "note_set_velocity",
      "notes_velocity",
      "note_remove",
    ],
    "ノートへ Tab で移り、Enter で選ぶ (⇧ で足す・外す)、矢印で動かす、Delete で消す。長さと強さは CLI",
  ),
] as const satisfies readonly Operation[];
