// シーンの行のキー (src/logic/keymap.ts の表の一部)。行のどのボタンにフォーカスがあっても、そのシーンに効く: 中身を決めるのは
// 行の部品 (src/components/SceneRow.tsx)。同じキーは、マス目では、選んだクリップに効く (効く場所が違う)。
import { cmd, DELETE, key, pointer, shiftCmd, TAB_THEN_ENTER, type Operation } from "./keyPress";
import { local } from "./localOps";

const PICK = "フォーカスを移すだけ (CLI は、シーンを番号か ID で直に指す)";
const row = "シーンの行のボタンへ Tab で移り、キーを押す";

export const SCENE_KEYS = [
  {
    id: "scene_next",
    label: "下のシーンへ移る",
    chords: [key("ArrowDown")],
    areas: ["scene"],
    repeat: true,
    produces: { kind: "ui", reason: PICK, build: local("next") },
  },
  {
    id: "scene_previous",
    label: "上のシーンへ移る",
    chords: [key("ArrowUp")],
    areas: ["scene"],
    repeat: true,
    produces: { kind: "ui", reason: PICK, build: local("previous") },
  },
  {
    id: "scene_move",
    label: "シーンを、クリップごと 1 つ上・下へ動かす (ポインターなら、番号をドラッグ)",
    chords: [cmd("ArrowUp"), cmd("ArrowDown")],
    areas: ["scene"],
    repeat: true,
    produces: {
      kind: "pointer",
      commands: ["scene_move"],
      how: row,
      build: (context) => local(context.key === "ArrowUp" ? "move_up" : "move_down")(context),
    },
  },
  {
    id: "scene_duplicate",
    label: "シーンを、クリップごとすぐ下に複製する",
    chords: [cmd("d")],
    areas: ["scene"],
    repeat: false,
    produces: { kind: "pointer", commands: ["scene_duplicate"], how: row, build: local("duplicate") },
  },
  {
    id: "scene_insert",
    label: "すぐ下に、空のシーンを挿す",
    chords: [shiftCmd("m")],
    areas: ["scene"],
    repeat: false,
    produces: { kind: "pointer", commands: ["scene_insert"], how: row, build: local("insert") },
  },
  {
    id: "scene_remove",
    label: "シーンを、クリップごと消す (確かめてから)",
    chords: DELETE,
    areas: ["scene"],
    repeat: false,
    produces: { kind: "pointer", commands: ["scene_remove"], how: TAB_THEN_ENTER, build: local("remove") },
  },
] as const satisfies readonly Operation[];

export const SCENES = [
  pointer("scene_rename", "シーンの名前を変える", ["scene_rename"], "シーンの番号へ Tab で移り、Enter か F2"),
] as const;
