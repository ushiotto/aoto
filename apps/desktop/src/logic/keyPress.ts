// キーを押したことを、操作の表 (src/logic/keymap.ts) の 1 行に当てる。React にも DOM にも依存しない。
//
// ここにあるのは、表の行の型と、当て方の決まり: 変換中のキーは当てない、入力欄が自分で使うキーは当てない、
// 押しっぱなしの繰り返しは押したものと同じ。どの行があるかは、表が決める。
import type { NoteId, Request, View } from "../types";
import type { Action, SentCommand } from "./action";
import type { KnobParam } from "./chain";
import { chordOf, isComposing, sameChord, type Chord, type Press } from "./chord";
import type { Chosen } from "./lanePicked";
import type { LocalOp } from "./localOp";
import type { Owner } from "./owner";
import type { FileAction } from "./fileRequests";
import type { Lifted, Picked, Slot } from "./picked";
import type { NoteClipboard } from "./noteCopies";

export { createNoteClipboard } from "./noteCopies";

export type { Chord, Press } from "./chord";

/** 開いているクリップの欄の中。 */
type InClip = "roll" | "clip" | "lane" | "warp";
/** キーが効く場所。フォーカスのある要素が、どの欄の中にあるかで決まる (src/logic/keyFocus.ts)。 */
export type Area = "global" | "grid" | "song" | InClip | "line" | "lfo" | "browser" | "pads" | "chain" | "dialog";

/** 開いているクリップの欄の中か。 */
export const inRoll = (area: Area): boolean => area === "roll" || area === "clip" || area === "lane" || area === "warp";

/** フォーカスのある要素の種類。自分でキーを使う要素 (入力欄・選択欄・ボタン) は、そのキーを登録簿に渡さない。 */
export type Field = "text" | "select" | "button" | null;

/** キーを押したときの、フォーカスの状況。 */
export interface Focus extends Chosen {
  area: Area;
  field: Field;
  /** フォーカスのあるノート (ピアノロールのノート)。なければ null。 */
  note: NoteId | null;
  /** Space を曲の再生と停止に渡す、と宣言したボタンか (ノート)。 */
  plays?: boolean;
  /** フォーカスのあるデバイスかセンド (トラックの欄)、オーディオクリップ。なければ null。 */
  owner?: Owner | null;
  /** フォーカスのあるつまみのパラメータ (EQ のハンドルは 2 つ: 左右の矢印で動くものと、上下で動くもの)。なければ空。 */
  params?: readonly KnobParam[];
  /** フォーカスのある要素とその外側の部品が、いま引き受ける操作。 */
  local: readonly LocalOp[];
}

/** 操作を決めるのに使う、いまの画面の状態。 */
export interface KeyState extends Pick<Picked, "selected" | "lifted"> {
  view: View | null;
  /** 写したノートを持つところ。 */
  clipboard?: NoteClipboard;
}

/** 画面だけの操作。アプリには何も送らない。 */
export type UiOp =
  | { type: "preferences" }
  | { type: "export" }
  | { type: "shortcuts" }
  | { type: "page"; song: boolean }
  | { type: "select"; slot: Slot }
  | { type: "lift"; lifted: Lifted }
  | { type: "local"; op: LocalOp }
  | { type: "copy"; copy: () => void }
  | { type: "focus"; step: 1 | -1 };

/** 操作が出すもの。どれも、画面のボタンが出すのと同じ値。 */
export type Effect =
  { kind: "actions"; actions: readonly Action[] } | { kind: "file"; action: FileAction } | { kind: "ui"; op: UiOp };

/** キーが当たった操作。`effect` が null なら、キーは引き受けるが、いまはすることがない (ブラウザの既定の動きも止める)。 */
export interface Resolved {
  id: string;
  effect: Effect | null;
}

export interface Context {
  state: KeyState;
  focus: Focus;
  /** 当たったキー (矢印の向きなど)。 */
  key: string;
}

export type CommandType = SentCommand["type"];

export type Produces =
  /** `Action` を出す (0 個なら、いまはすることがない)。`commands` は、出しうる Command の種類。 */
  | { kind: "actions"; commands: readonly CommandType[]; build: (context: Context) => readonly Action[] }
  | { kind: "file"; action: FileAction }
  /** Command ではない依頼を送るボタン (音声の設定、閉じる手順の選択)。`cli` は、同じことをする CLI の行。 */
  | {
      kind: "request";
      ops: readonly Exclude<Request["op"], "dispatch">[];
      cli: string;
      how: string;
      /** キーがあるなら、キーを押したときに、ボタンと同じことをする部品への操作。 */
      build?: (context: Context) => UiOp | null;
    }
  /** 画面だけの操作。`reason` は、CLI に同じ操作が無い理由。 */
  | { kind: "ui"; reason: string; build: (context: Context) => UiOp | null }
  /** 画面にはあるが、表が値を決められない操作 (対象や値を、ポインターか、押したときの部品が決める)。`how` は、キーボードでの行き方。
   *  キーがあるなら、`build` が、値を決める部品への操作。 */
  | { kind: "pointer"; commands: readonly CommandType[]; how: string; build?: (context: Context) => UiOp | null };

export interface Operation {
  id: string;
  /** 一覧とツールチップに出す名前。 */
  label: string;
  /** 既定のキー。無ければ空 (ボタンには Tab で行ける)。 */
  chords: readonly Chord[];
  /** キーが効く場所。`global` は、ダイアログ以外のどこでも。 */
  areas: readonly Area[];
  /** 押しっぱなしの繰り返しも、押したものとして扱うか (相対的な操作は積み重なる)。 */
  repeat: boolean;
  /**
   * 文字を打つ欄・選択欄にフォーカスがあっても効くか。書かなければ、効かない: 名前を打っているあいだに、
   * うしろのクリップが増えたり消えたりしない。欄が自分で使うキーは、書いても効かない ({@link fieldKeeps})。
   */
  typing?: true;
  produces: Produces;
}

export const shift = (name: string): Chord => ({ key: name, shift: true });
export const cmd = (key: string): Chord => ({ key, meta: true });
export const shiftCmd = (key: string): Chord => ({ key, meta: true, shift: true });
export const key = (name: string): Chord => ({ key: name });
export const option = (arrow: string): Chord => ({ key: arrow, alt: true });
export const ARROWS: readonly Chord[] = [key("ArrowLeft"), key("ArrowRight"), key("ArrowUp"), key("ArrowDown")];
export const FINE_ARROWS: readonly Chord[] = ARROWS.map((arrow) => shift(arrow.key));
export const DELETE: readonly Chord[] = [key("Backspace"), key("Delete")];

export const TAB_THEN_ENTER = "Tab でボタンへ移り、Enter か Space";

/** 表の行。`Id` は、名前そのものの型: 部品が名乗れる操作 (`OperationId`) を、表から作るため。 */
type Row<Id extends string> = Operation & { id: Id };

export const file = <Id extends FileAction>(id: Id, label: string, chords: readonly Chord[]): Row<Id> => ({
  id,
  label,
  chords,
  areas: ["global"],
  repeat: false,
  typing: true,
  produces: { kind: "file", action: id },
});

/** キーの無い操作。 */
const NO_KEY = { chords: [], areas: [], repeat: false };

export const button = <Id extends string>(
  id: Id,
  label: string,
  commands: readonly CommandType[],
  action: Action,
): Row<Id> => ({
  id,
  label,
  ...NO_KEY,
  produces: { kind: "actions", commands, build: () => [action] },
});

export const pointer = <Id extends string>(
  id: Id,
  label: string,
  commands: readonly CommandType[],
  how: string,
): Row<Id> => ({
  id,
  label,
  ...NO_KEY,
  produces: { kind: "pointer", commands, how },
});

/** キーの無い、画面だけのボタン。`reason` は、CLI に同じ操作が無い理由。 */
export const screenOnly = <Id extends string>(id: Id, label: string, reason: string): Row<Id> => ({
  id,
  label,
  ...NO_KEY,
  produces: { kind: "ui", reason, build: () => null },
});

export const request = <Id extends string>(
  id: Id,
  label: string,
  ops: Extract<Produces, { kind: "request" }>["ops"],
  cli: string,
): Row<Id> => ({
  id,
  label,
  ...NO_KEY,
  produces: { kind: "request", ops, cli, how: TAB_THEN_ENTER },
});

export const POINTER_ONLY = "ポインターで位置を決める。キーボードからは CLI";

/** 入力欄が、自分の編集に使う ⌘ つきのキー (欄の中の取り消し、すべて選ぶ、切り取り・コピー・貼り付け、行の端への移動)。 */
const TEXT_EDITING = new Set(["z", "a", "c", "v", "x", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Backspace"]);

/**
 * フォーカスのある要素が、このキーを自分で使うか。使うなら、登録簿は何もしない (ブラウザの既定の動きに任せる)。
 * 決まりは、ここ 1 か所:
 *
 * - 入力欄・選択欄 (`input`、`textarea`、`select`、contenteditable): 文字のキー、Space、Delete / Backspace、矢印、
 *   そして欄の中の編集の ⌘ つきのキー (⌘Z は欄の取り消し)。選択欄は、Enter も (選択肢を開く)。
 *   Escape と Enter (入力の確定・やめる) と、ほかの ⌘ つきのキー (⌘S など) は渡すが、効くのは、欄の中でも効くと
 *   表に書いてある操作だけ ({@link Operation.typing})。1 行の欄では使わない下向きの矢印は、並んだものへ移る部品 (音を探す欄) の中なら渡す。
 * - ボタン: Space と Enter (押す)。ただし、その上で Enter が別の操作を始める部品 (トラック名) では、Enter を渡す。
 *   選んで聞くもの (ノート) は、Space を渡すと宣言する。⌥ つきの Enter は、ボタンを押さないので、渡す。
 */
export function fieldKeeps(chord: Chord, focus: Pick<Focus, "field" | "local" | "plays">): boolean {
  const { field } = focus;
  if (field === null) return false;
  if (field === "button" && chord.key === " ") return focus.plays !== true;
  if (field === "button") return chord.key === "Enter" && chord.alt !== true && !focus.local.includes("edit");
  if (chord.meta === true) return TEXT_EDITING.has(chord.key);
  if (chord.key === "Escape" || chord.key === "Tab") return false;
  if (chord.key === "Enter") return field === "select";
  if (chord.key === "ArrowDown" && chord.shift !== true && field === "text") return !focus.local.includes("next");
  return true;
}

/** その操作のキーが、この場所で効くか。`global` は、ダイアログ以外のどこでも。 */
export const appliesIn = (operation: Pick<Operation, "areas">, area: Area): boolean =>
  area === "dialog"
    ? operation.areas.includes("dialog")
    : operation.areas.includes("global") || operation.areas.includes(area);

const isTyping = ({ field }: Focus): boolean => field === "text" || field === "select";

function effectOf(operation: Operation, context: Context): Effect | null {
  const { produces } = operation;
  switch (produces.kind) {
    case "actions": {
      const actions = produces.build(context);
      return actions.length === 0 ? null : { kind: "actions", actions };
    }
    case "file":
      return { kind: "file", action: produces.action };
    case "ui":
    case "pointer":
    case "request": {
      const op = produces.build?.(context) ?? null;
      return op === null ? null : { kind: "ui", op };
    }
    default:
      return produces satisfies never;
  }
}

/**
 * 押したキーに当たる操作。当たらなければ null (ブラウザの既定の動きに任せる)。
 *
 * - 変換中 (日本語入力) のキーは、どの操作にも当たらない。
 * - フォーカスのある入力欄・ボタンが自分で使うキーは、当たらない ({@link fieldKeeps})。
 * - 押しっぱなしの繰り返しは、押したものと同じ。ただし、繰り返すと困る操作 (保存、開け閉め、消す) は、
 *   繰り返しのあいだ、何もしない。ダイアログのボタンも、押しっぱなしでは押せない。
 */
export function resolveIn(
  operations: readonly Operation[],
  press: Press,
  focus: Focus,
  state: KeyState,
): Resolved | null {
  if (isComposing(press)) return null;
  const chord = chordOf(press);
  // 押したままのキーで、出てきたばかりのダイアログのボタンを押させない。
  if (
    press.repeat &&
    focus.area === "dialog" &&
    focus.field === "button" &&
    (press.key === "Enter" || press.key === " ")
  )
    return { id: "held", effect: null };
  if (chord === null || fieldKeeps(chord, focus)) return null;
  const operation = operations.find(
    (candidate) =>
      appliesIn(candidate, focus.area) &&
      (candidate.typing === true || !isTyping(focus)) &&
      candidate.chords.some((own) => sameChord(own, chord)),
  );
  if (operation === undefined) return null;
  if (press.repeat && !operation.repeat) return { id: operation.id, effect: null };
  return { id: operation.id, effect: effectOf(operation, { state, focus, key: chord.key }) };
}
