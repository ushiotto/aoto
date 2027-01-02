// キーの登録簿 (src/logic/keymap.ts) を、人が読む形にする: ボタンのツールチップ、ショートカットの一覧、docs/shortcuts.md。
// どれも表から作る (キーを、ここにも部品にも書かない)。
import { FILE_CLI } from "./cliFiles";
import { sameChord } from "./chord";
import { chordsOf, isSign } from "./keyText";
import type { Chord, Area, Operation, Produces } from "./keyPress";
import { TAB_THEN_ENTER } from "./keyRow";

const KEY_NAMES: Readonly<Record<string, string>> = {
  " ": "Space",
  Escape: "Esc",
  Enter: "Enter",
  Backspace: "⌫",
  Delete: "⌦",
  ArrowLeft: "←",
  ArrowRight: "→",
  ArrowUp: "↑",
  ArrowDown: "↓",
  Tab: "Tab",
};

/** キーの表示 (macOS の書き方: `⌥⇧⌘S` の順)。 */
export function formatChord(chord: Chord): string {
  const name = KEY_NAMES[chord.key] ?? (chord.key.length === 1 ? chord.key.toUpperCase() : chord.key);
  return `${chord.alt === true ? "⌥" : ""}${chord.shift === true ? "⇧" : ""}${chord.meta === true ? "⌘" : ""}${name}`;
}

/** 文字で書いたキー (`cmd+shift+s`) の表示 (`⇧⌘S`)。 */
export const keyName = (text: string): string =>
  chordsOf(text)
    .slice(0, 1)
    .map((chord) => formatChord(chord))
    .join("");

export const AREA_NAMES: Readonly<Record<Area, string>> = {
  global: "どこでも",
  grid: "セッション",
  track: "トラックの見出し",
  scene: "シーンの行",
  song: "曲",
  roll: "ピアノロール",
  velocity: "強さの欄",
  clip: "オーディオクリップの欄",
  lane: "エンベロープの欄",
  line: "曲の線の欄",
  warp: "ワープのマーカーの帯",
  slice: "切れ目の帯",
  table: "音から切る範囲の端",
  lfo: "LFO のつまみ",
  browser: "見つけた音",
  pads: "ドラムのパッド",
  chain: "デバイスチェーン",
  dialog: "ダイアログ",
};

/** 一覧の 1 行。 */
export interface ShortcutRow {
  id: string;
  label: string;
  /** キー (`⌘W / ⌘Q`)。無ければ空。 */
  keys: string;
  /** 効く場所。キーが無ければ、キーボードでの行き方。 */
  where: string;
  /** 同じ操作の CLI (`aoto --live undo`)。画面だけの操作は、空。 */
  cli: string;
}

const cliName = (command: string) => `aoto --live ${command.replaceAll("_", "-")}`;

function cliOf(produces: Produces): string {
  switch (produces.kind) {
    case "actions":
    case "pointer":
      return produces.commands.map((command) => cliName(command)).join(" / ");
    case "file":
      return FILE_CLI[produces.action];
    case "request":
      return produces.cli;
    case "ui":
      return "";
    default:
      return produces satisfies never;
  }
}

/** 文の中の `{clip_cut}` を、その操作のいまのキーにする。人が替えられるキーは、文に直には書かない (src/logic/keyGuard.ts)。 */
const withKeys = (text: string, operations: readonly Operation[]): string =>
  text.replaceAll(/\{(\w+)\}/gu, (_, id: string) => shortcutOf(id, operations));

function whereOf(operation: Operation, operations: readonly Operation[]): string {
  const { produces } = operation;
  const places = operation.areas.map((area) => AREA_NAMES[area]).join("・");
  const how = "how" in produces ? withKeys(produces.how, operations) : TAB_THEN_ENTER;
  if (places === "") return how;
  // はじめからキーの無い操作は、いまの行き方と、キーを付けたら効く場所。人がキーをなくした操作は、効く場所だけ。
  return operation.unkeyed === true && operation.chords.length === 0 ? `${how}。キーを付けると: ${places}` : places;
}

/** 人が付けた記号のキーは、⇧ のない形とある形の 2 つになる (src/logic/keyText.ts の `chordsOf`)。見せるのは、前のほうだけ。 */
const isTwin = (chord: Chord, before: Chord | undefined): boolean =>
  before !== undefined && isSign(chord.key) && before.shift !== true && sameChord({ ...before, shift: true }, chord);

const keysOf = ({ chords }: Operation): string =>
  chords
    .filter((chord, at) => !isTwin(chord, chords[at - 1]))
    .map((chord) => formatChord(chord))
    .join(" / ");

/** 一覧 (ショートカットの欄、docs/shortcuts.md) の行。表の順。 */
export function shortcutRows(operations: readonly Operation[]): ShortcutRow[] {
  return operations.map((operation) => ({
    id: operation.id,
    label: operation.label,
    keys: keysOf(operation),
    where: whereOf(operation, operations),
    cli: cliOf(operation.produces),
  }));
}

// 答えのたびに、空のスロットの数だけ尋ねられる。一覧は作らず、その操作だけを見る。
const operationOf = (id: string, operations: readonly Operation[]) =>
  operations.find((operation) => operation.id === id);

/** 人がキーをなくした操作の、文の中での書き方。 */
const KEYLESS = "(キーなし)";

/** 文の中に書く、その操作のキー (`⌘Z`)。いくつもの操作 (向きごとの行) なら、キーのあるものを並べる (`← / →`)。 */
export function shortcutOf(ids: string | readonly string[], operations: readonly Operation[]): string {
  const named = [ids].flat().map((id) => operationOf(id, operations));
  const keys = named.flatMap((operation) => (operation === undefined ? [] : [keysOf(operation)]));
  return keys.filter((text) => text !== "").join(" / ") || KEYLESS;
}

/** ボタンのツールチップ: 操作の名前と、キー (`保存 (⌘S)`)。 */
export function tooltipOf(id: string, operations: readonly Operation[]): string {
  const operation = operationOf(id, operations);
  if (operation === undefined) return "";
  const keys = keysOf(operation);
  return keys === "" ? operation.label : `${operation.label} (${keys})`;
}

const MARKDOWN_HEAD = [
  "| 操作 | キー | 効く場所 / キーボードでの行き方 | 同じ操作の CLI |",
  "| --- | --- | --- | --- |",
];

/** 表の 1 マス。`|` は、`\`` の中でもマスを終わらせるので、どこでも逃がす。 */
const cell = (text: string) => (text === "" ? "—" : text.replaceAll("|", "\\|"));
const code = (text: string) => (text === "" ? "—" : `\`${cell(text)}\``);

/** docs/shortcuts.md の表 (Markdown)。手で書かない: この表から作り、テストが比べる (src/test/shortcutsDoc.test.ts)。 */
export function shortcutMarkdown(operations: readonly Operation[]): string {
  const rows = shortcutRows(operations).map(
    (row) => `| ${cell(row.label)} | ${cell(row.keys)} | ${cell(row.where)} | ${code(row.cli)} |`,
  );
  return [...MARKDOWN_HEAD, ...rows].join("\n");
}
