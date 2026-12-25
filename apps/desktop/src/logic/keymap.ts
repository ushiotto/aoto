// キーボードの操作の登録簿。画面が受け付けるキーは、すべてこの表から決まる。React にも DOM にも依存しない。
//
// 表の 1 行は「操作」: 名前、既定のキー、効く場所、そして出すもの。出すものは、画面のボタンと同じ値だけ:
// `Action` (run に渡す)、`FileAction` (runFile に渡す)、画面だけの操作 (欄の開け閉め、選択の移動)。
// キー専用の送り口は無い: 前提の付け方・送らなかった操作の数・応答待ちは、ボタンと同じ道 (src/logic/outbox.ts) を通る。
//
// 再生の操作 (R12 / #27 の再生・停止・ループ) は、Command が入ったら、ここに行を足す: `play_stop` の `build` を
// その Command 1 つに替え、ループなどは新しい行にする。キーを決める場所は、ここだけ。
import { deleteClip, deleteNote, moveSelection, nudgeNote, playOrStop } from "./keyActions";
import {
  ARROWS,
  button,
  cmd,
  DELETE,
  file,
  key,
  pointer,
  POINTER_ONLY,
  resolveIn,
  shiftCmd,
  TAB_THEN_ENTER,
  type Context,
  type Focus,
  type KeyState,
  type LocalOp,
  type Operation,
  type Press,
  type Resolved,
  type UiOp,
} from "./keyPress";
import { addScene, addTrack, REDO, stepTempo, UNDO } from "./trackCommands";

const local =
  (...ops: readonly LocalOp[]) =>
  ({ focus }: Context): UiOp | null => {
    const op = ops.find((candidate) => focus.local.includes(candidate));
    return op === undefined ? null : { type: "local", op };
  };

const PANEL = "欄を開け閉めするだけで、アプリの状態は変えない";
const PART = "部品が持つ編集中の状態 (確認・入力の途中・ドラッグ) を動かすだけで、アプリには何も送らない";

/**
 * 操作の一覧。画面が受け付けるキーと、画面が送る操作のすべて (キーの無いものも)。
 *
 * - キーを足す・変える: ここだけ。同じ場所で同じキーを 2 つの操作に付けると、テストが落ちる ({@link registryProblems})。
 * - 画面にボタンを足す: その Command を出す行を、ここに足す (キーが無くてもよい)。足さないと、テストが落ちる
 *   (src/test/keymap.test.ts)。
 */
export const OPERATIONS: readonly Operation[] = [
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
    label: "鳴っていれば、すべて止める。止まっていれば、選んだスロットのシーンを鳴らす",
    chords: [key(" ")],
    areas: ["global"],
    repeat: false,
    produces: { kind: "actions", commands: ["track_stop", "scene_launch"], build: playOrStop },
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
    label: "名前の入力を確定する。トラック名の上では、名前を書き換える",
    chords: [key("Enter")],
    areas: ["global"],
    repeat: false,
    produces: { kind: "ui", reason: PART, build: local("commit", "edit") },
  },
  {
    id: "rename",
    label: "トラック名の上で、名前を書き換える",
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
    produces: {
      kind: "ui",
      reason: "フォーカスをダイアログの中に留めるだけ",
      build: () => ({ type: "focus", step: 1 }),
    },
  },
  {
    id: "focus_previous",
    label: "ダイアログの前のボタンへ",
    chords: [{ key: "Tab", shift: true }],
    areas: ["dialog"],
    repeat: true,
    produces: {
      kind: "ui",
      reason: "フォーカスをダイアログの中に留めるだけ",
      build: () => ({ type: "focus", step: -1 }),
    },
  },
  // ---- キーの無い操作 (ボタン)。値が決まっているので、あとからキーを付けられる ----
  button("tempo_up", "テンポを 1 上げる", ["tempo_set"], stepTempo(1)),
  button("tempo_down", "テンポを 1 下げる", ["tempo_set"], stepTempo(-1)),
  button("track_add", "トラックを足す", ["track_add"], addTrack),
  button("scene_add", "シーンを足す", ["scene_add"], addScene),
  // ---- キーが値を決められない操作 (対象や値は、押したボタン・ポインターの位置で決まる) ----
  pointer(
    "slot_click",
    "クリップを鳴らして開く / 空のスロットで止める・クリップを作る",
    ["clip_launch", "track_stop", "clip_set"],
    TAB_THEN_ENTER,
  ),
  pointer("scene_launch", "シーンを鳴らす", ["scene_launch"], TAB_THEN_ENTER),
  pointer("track_rename", "トラックの名前を変える", ["track_rename"], "トラック名へ Tab で移り、Enter か F2"),
  pointer("track_remove", "トラックを消す", ["track_remove"], TAB_THEN_ENTER),
  pointer("device_param", "音作りの値を変える (音源、歪み、フィルター、音量)", ["device_set_param"], TAB_THEN_ENTER),
  pointer("clip_length", "クリップの長さを半分・倍にする", ["clip_set_length"], TAB_THEN_ENTER),
  pointer("notes_clear", "クリップのノートをすべて消す", ["notes_clear"], TAB_THEN_ENTER),
  pointer("clip_clear", "クリップを消す", ["clip_clear"], TAB_THEN_ENTER),
  pointer("note_add", "ノートを置く", ["note_add"], POINTER_ONLY),
  pointer(
    "note_drag",
    "ノートを動かす・長さと強さを変える・クリックで消す",
    ["note_move", "note_set_length", "note_set_velocity", "note_remove"],
    "ノートへ Tab で移り、矢印で動かす・Delete で消す。長さと強さは CLI",
  ),
];

/** 押したキーに当たる操作 (src/logic/keyPress.ts の決まりで、この表に当てる)。当たらなければ null。 */
export const resolve = (press: Press, focus: Focus, state: KeyState): Resolved | null =>
  resolveIn(OPERATIONS, press, focus, state);
