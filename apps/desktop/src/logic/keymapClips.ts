// クリップのキー: 作る・消す・運ぶ (src/logic/keymap.ts の表の一部)。持つだけでは何も送らず、置いたときに Command を 1 つ送る。
import {
  createSelected,
  deleteClip,
  duplicateSelected,
  liftSelected,
  moveSelection,
  pasteLifted,
  putSelected,
} from "./keyActions";
import { cmd, DELETE, shiftCmd, type Operation, type Produces } from "./keyPress";
import { turns, type Arrow } from "./keyTurns";

const LIFT = "持っているだけの、画面の状態 (CLI の clip-move / clip-copy は、元と行き先を 1 度に指す)";

export const CLIP_KEYS = [
  {
    id: "clip_create",
    label: "選んだ空のスロットにクリップを作る (何も鳴っていないトラックでは、ダブルクリックでも)",
    chords: [shiftCmd("m")],
    areas: ["grid"],
    repeat: false,
    produces: { kind: "actions", commands: ["clip_set"], build: createSelected },
  },
  {
    id: "clip_delete",
    label: "選んだスロットのクリップを消す",
    chords: DELETE,
    areas: ["grid"],
    repeat: false,
    produces: { kind: "actions", commands: ["clip_clear"], build: deleteClip },
  },
  {
    id: "clip_cut",
    label: "選んだクリップを切り取る (貼り付けるまで、もとのスロットに残る。Esc でやめる)",
    chords: [cmd("x")],
    areas: ["grid"],
    repeat: false,
    produces: { kind: "ui", reason: LIFT, build: liftSelected("move") },
  },
  {
    id: "clip_lift",
    label: "選んだクリップをコピーする",
    chords: [cmd("c")],
    areas: ["grid"],
    repeat: false,
    produces: { kind: "ui", reason: LIFT, build: liftSelected("copy") },
  },
  {
    id: "clip_paste",
    label: "切り取った・コピーしたクリップを、選んだ空のスロットに置く",
    chords: [cmd("v")],
    areas: ["grid"],
    repeat: false,
    produces: { kind: "actions", commands: ["clip_move", "clip_copy"], build: pasteLifted },
  },
  {
    id: "clip_duplicate",
    label: "選んだクリップを、下の最初の空のスロットへ複製する",
    chords: [cmd("d")],
    areas: ["grid"],
    repeat: false,
    produces: { kind: "actions", commands: ["clip_duplicate"], build: duplicateSelected },
  },
  {
    id: "clip_to_song",
    label: "選んだクリップを、曲の終わりに置く",
    chords: [shiftCmd("d")],
    areas: ["grid"],
    repeat: false,
    produces: { kind: "actions", commands: ["arrange_add"], build: putSelected },
  },
] as const satisfies readonly Operation[];

const select = (way: Arrow): Produces => ({
  kind: "ui",
  reason: "選択は画面だけの状態 (CLI は、対象を番号か ID で直に指す)",
  build: moveSelection(way),
});

/** マス目の中で、選ぶスロットを動かす。 */
export const SLOT_KEYS = [
  ...turns("slot_select", { areas: ["grid"] }, [
    { way: "left", label: "左のスロットを選ぶ", produces: select("left") },
    { way: "right", label: "右のスロットを選ぶ", produces: select("right") },
    { way: "up", label: "上のスロットを選ぶ", produces: select("up") },
    { way: "down", label: "下のスロットを選ぶ", produces: select("down") },
  ]),
] as const satisfies readonly Operation[];
