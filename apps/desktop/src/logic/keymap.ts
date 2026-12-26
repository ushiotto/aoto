// キーボードの操作の登録簿。画面が受け付けるキーは、すべてこの表から決まる。React にも DOM にも依存しない。
//
// 表の 1 行は「操作」: 名前、既定のキー、効く場所、そして出すもの。出すものは、画面のボタンと同じ値だけ:
// `Action` (run に渡す)、`FileAction` (runFile に渡す)、画面だけの操作 (欄の開け閉め、選択の移動)。
// キー専用の送り口は無い: 前提の付け方・送らなかった操作の数・応答待ちは、ボタンと同じ道 (src/logic/outbox.ts) を通る。
//
// Space (再生・停止) は、切り替えの Command 1 つを出す。画面が「鳴っているか」を見て送り分けると、答えの前にもう 1 度
// 押したときに同じ向きを 2 度送る。キーを決める場所は、ここだけ。
import { createSelected, deleteClip, deleteNote, moveSelection, nudgeNote } from "./keyActions";
import { KNOB_COMMANDS, nudgeDevice, nudgeParam, resetFocused } from "./chainKeys";
import { CLIP_KEYS } from "./keymapClips";
import { KEYLESS } from "./keyless";
import {
  ARROWS,
  cmd,
  DELETE,
  FINE_ARROWS,
  file,
  key,
  resolveIn,
  shiftCmd,
  type Context,
  type Focus,
  type KeyState,
  type LocalOp,
  type Operation,
  type Press,
  type Resolved,
  type UiOp,
} from "./keyPress";
import { REDO, UNDO } from "./trackCommands";
import { TOGGLE } from "./transport";

const local =
  (...ops: readonly LocalOp[]) =>
  ({ focus }: Context): UiOp | null => {
    const op = ops.find((candidate) => focus.local.includes(candidate));
    return op === undefined ? null : { type: "local", op };
  };

const PANEL = "欄を開け閉めするだけで、アプリの状態は変えない";
const PART = "部品が持つ編集中の状態 (確認・入力の途中・ドラッグ) を動かすだけで、アプリには何も送らない";
/** ダイアログのボタンを移る操作の理由。 */
const FOCUS = "フォーカスをダイアログの中に留めるだけ";

/**
 * 操作の一覧。画面が受け付けるキーと、画面が送る操作のすべて (キーの無いものも)。
 *
 * - キーを足す・変える: ここだけ。同じ場所で同じキーを 2 つの操作に付けると、テストが落ちる ({@link registryProblems})。
 * - 画面にボタンを足す: その操作の行を足す (キーが無ければ src/logic/keyless.ts)。ボタンは src/components/OpButton.tsx で
 *   描き、行の `id` を名乗る。足さないと、lint か型かテスト (src/test/registry.test.ts、operations.test.tsx) が落ちる。
 */
const TABLE = [
  file("new", "新規プロジェクト", [cmd("n")]),
  file("open", "プロジェクトを開く", [cmd("o")]),
  file("save", "保存", [cmd("s")]),
  file("save_as", "別名で保存", [shiftCmd("s")]),
  file("close", "窓を閉じる (アプリを終える)", [cmd("w"), cmd("q")]),
  {
    id: "undo",
    label: "取り消す",
    chords: [cmd("z")],
    areas: ["global"],
    repeat: true,
    produces: { kind: "actions", commands: ["undo"], build: () => [UNDO] },
  },
  {
    id: "redo",
    label: "やり直す",
    chords: [shiftCmd("z")],
    areas: ["global"],
    repeat: true,
    produces: { kind: "actions", commands: ["redo"], build: () => [REDO] },
  },
  {
    id: "play_stop",
    label: "再生する・止める",
    chords: [key(" ")],
    areas: ["global"],
    repeat: false,
    produces: { kind: "actions", commands: ["transport_toggle"], build: () => [TOGGLE] },
  },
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
  ...CLIP_KEYS,
  {
    id: "slot_select",
    label: "選ぶスロットを隣へ動かす",
    chords: ARROWS,
    areas: ["grid"],
    repeat: true,
    produces: { kind: "ui", reason: "選択は画面だけの状態 (CLI は、対象を番号か ID で直に指す)", build: moveSelection },
  },
  {
    id: "note_delete",
    label: "フォーカスのあるノートを消す",
    chords: DELETE,
    areas: ["roll"],
    repeat: false,
    produces: { kind: "actions", commands: ["note_remove"], build: deleteNote },
  },
  {
    id: "note_nudge",
    label: "フォーカスのあるノートを動かす (←→ 16 分音符、↑↓ 半音)",
    chords: ARROWS,
    areas: ["roll"],
    repeat: true,
    produces: { kind: "actions", commands: ["note_move"], build: nudgeNote },
  },
  {
    id: "param_step",
    label: "フォーカスのあるつまみを 1 刻み動かす (EQ のハンドルは、←→ 周波数、↑↓ ゲイン)",
    chords: ARROWS,
    areas: ["chain", "clip"],
    repeat: true,
    produces: { kind: "actions", commands: KNOB_COMMANDS, build: nudgeParam(false) },
  },
  {
    id: "param_step_fine",
    label: "フォーカスのあるつまみを細かく動かす",
    chords: FINE_ARROWS,
    areas: ["chain", "clip"],
    repeat: true,
    produces: { kind: "actions", commands: KNOB_COMMANDS, build: nudgeParam(true) },
  },
  {
    id: "param_reset",
    label: "フォーカスのあるつまみを既定値に戻す",
    chords: DELETE,
    areas: ["chain", "clip"],
    repeat: false,
    produces: { kind: "actions", commands: KNOB_COMMANDS, build: resetFocused },
  },
  {
    id: "device_shift",
    label: "フォーカスのあるデバイスを、チェーンの中で 1 つ前・1 つうしろへ動かす",
    chords: [cmd("ArrowUp"), cmd("ArrowDown")],
    areas: ["chain"],
    repeat: true,
    produces: { kind: "actions", commands: ["device_move"], build: nudgeDevice },
  },
  {
    id: "preferences",
    label: "音声の設定を開く・閉じる",
    chords: [cmd(",")],
    areas: ["global"],
    repeat: false,
    produces: { kind: "ui", reason: PANEL, build: () => ({ type: "preferences" }) },
  },
  {
    id: "shortcuts",
    label: "ショートカットの一覧を開く (Esc で閉じる)",
    chords: [cmd("/")],
    areas: ["global"],
    repeat: false,
    produces: { kind: "ui", reason: PANEL, build: () => ({ type: "shortcuts" }) },
  },
  {
    id: "cancel",
    label: "やめる (ドラッグ、確認、名前の入力)。開いている欄・ダイアログを閉じる",
    chords: [key("Escape")],
    areas: ["global", "dialog"],
    repeat: false,
    produces: { kind: "ui", reason: PART, build: local("cancel") },
  },
  {
    id: "confirm",
    label: "名前や値の入力を確定する。トラック名・つまみの上では、書き換えを始める",
    chords: [key("Enter")],
    areas: ["global"],
    repeat: false,
    produces: { kind: "ui", reason: PART, build: local("commit", "edit") },
  },
  {
    id: "rename",
    label: "トラック名の上で名前を、つまみの上で値を書き換える",
    chords: [key("F2")],
    areas: ["global"],
    repeat: false,
    produces: { kind: "ui", reason: PART, build: local("edit") },
  },
  {
    id: "focus_next",
    label: "ダイアログの次のボタンへ",
    chords: [key("Tab")],
    areas: ["dialog"],
    repeat: true,
    produces: { kind: "ui", reason: FOCUS, build: () => ({ type: "focus", step: 1 }) },
  },
  {
    id: "focus_previous",
    label: "ダイアログの前のボタンへ",
    chords: [{ key: "Tab", shift: true }],
    areas: ["dialog"],
    repeat: true,
    produces: { kind: "ui", reason: FOCUS, build: () => ({ type: "focus", step: -1 }) },
  },
  ...KEYLESS,
] as const satisfies readonly Operation[];

/** 表にある操作の名前。ボタン (src/components/OpButton.tsx) は、このどれかを名乗る。 */
export type OperationId = (typeof TABLE)[number]["id"];

export const OPERATIONS: readonly Operation[] = TABLE;

/** 押したキーに当たる操作 (src/logic/keyPress.ts の決まりで、この表に当てる)。当たらなければ null。 */
export const resolve = (press: Press, focus: Focus, state: KeyState): Resolved | null =>
  resolveIn(OPERATIONS, press, focus, state);
