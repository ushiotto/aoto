// ピアノロールのノートのキー (src/logic/keymap.ts の表の一部)。
import { ARROWS, cmd, DELETE, shift, type Operation } from "./keyPress";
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
