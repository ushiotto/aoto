// シーンの行のキー (src/logic/keymap.ts の表の一部)。行のどのボタンにフォーカスがあっても、そのシーンに効く: 中身を決めるのは
// 行の部品 (src/components/SceneRow.tsx)。同じキーは、マス目では、選んだクリップに効く (効く場所が違う)。
import { cmd, DELETE, key, shiftCmd, type Operation, type Produces } from "./keyPress";
import { pointer, screenOnly, TAB_THEN_ENTER } from "./keyRow";
import { turns } from "./keyTurns";
import type { LocalOp } from "./localOp";
import { local } from "./localOps";

const PICK = "フォーカスを移すだけ (CLI は、シーンを番号か ID で直に指す)";
const row = "シーンの行のボタンへ Tab で移り、キーを押す";

const move = (op: LocalOp): Produces => ({ kind: "pointer", commands: ["scene_move"], how: row, build: local(op) });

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
  ...turns("scene_move", { areas: ["scene"], held: { meta: true } }, [
    {
      way: "up",
      label: "シーンを、クリップごと 1 つ上へ動かす (ポインターなら、番号をドラッグ)",
      produces: move("move_up"),
    },
    {
      way: "down",
      label: "シーンを、クリップごと 1 つ下へ動かす (ポインターなら、番号をドラッグ)",
      produces: move("move_down"),
    },
  ]),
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

const IN_FOLLOW = `シーンの行の「»」を開き、${TAB_THEN_ENTER}`;

export const SCENES = [
  pointer("scene_rename", "シーンの名前を変える", ["scene_rename"], "シーンの番号へ Tab で移り、Enter か {rename}"),
  screenOnly("scene_follow_open", "行のフォローアクションの欄を開く・閉じる", "欄を開け閉めするだけで、中身は変えない"),
  pointer(
    "scene_follow_settings",
    "起動した行が決めた長さだけ鳴ったあとにすること (行のフォローアクション) を選ぶ",
    ["scene_set_follow", "scene_clear_follow"],
    "シーンの行の「»」を開き、選択欄へ Tab で移り、矢印で選ぶ",
  ),
  pointer("scene_follow_chance", "行のフォローアクション A になる割合を変える", ["scene_set_follow"], IN_FOLLOW),
  pointer("scene_follow_count", "行のフォローアクションの間隔を変える", ["scene_set_follow"], IN_FOLLOW),
] as const;
