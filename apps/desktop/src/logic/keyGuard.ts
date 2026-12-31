// キーの登録簿 (src/logic/keymap.ts) の検査。表の間違いを、直し方つきの文にする (src/test/keymap.test.ts が使う)。
import { FILE_CLI } from "./cliFiles";
import { hasCliLine } from "./cliOrder";
import { AREA_NAMES, formatChord } from "./keyHelp";
import { OPERATIONS } from "./keymap";
import { appliesIn, type Area, type Chord, type Operation } from "./keyPress";

const CONCRETE_AREAS: readonly Area[] = [
  "global",
  "grid",
  "song",
  "roll",
  "velocity",
  "clip",
  "lane",
  "line",
  "warp",
  "slice",
  "table",
  "lfo",
  "browser",
  "chain",
  "dialog",
];

/** 検査のために見る、操作の形 (表の行と同じ。Command の名前は、ただの文字列として見る)。 */
interface Declared {
  id: string;
  chords: readonly Chord[];
  areas: readonly Area[];
  produces:
    | { kind: "actions" | "pointer"; commands: readonly string[]; how?: string }
    | { kind: "file"; action: string }
    | { kind: "request"; ops: readonly string[]; cli: string }
    | { kind: "ui"; reason: string };
}

/** 依頼と同じことをする CLI のサブコマンド: 依頼の名前のまま。書き出しだけは、`render`。 */
const subcommandOf = (op: string): string => (op === "export" ? "render" : op.replaceAll("_", "-"));

/**
 * 表の間違い。空なら正しい。
 *
 * - 同じ場所で、同じキーが 2 つの操作に付いている (`global` の操作は、ダイアログ以外のどの場所とも重なる)。
 * - キーがあるのに、効く場所が無い。
 * - アプリに送る操作なのに、同じ操作の CLI の行が無い (知らない Command・ファイル操作)。
 * - 画面だけの操作・キーの無い操作に、理由・行き方が書いていない。
 * - 名前が重なっている。
 */
export function registryProblems(operations: readonly Declared[]): string[] {
  const problems: string[] = [];
  const ids = operations.map((operation) => operation.id);
  for (const id of new Set(ids.filter((candidate, at) => ids.indexOf(candidate) !== at))) {
    problems.push(`${id}: 同じ名前の操作が 2 つあります。名前を変えてください。`);
  }
  for (const area of CONCRETE_AREAS) {
    const seen = new Map<string, string>();
    for (const operation of operations.filter((candidate) => appliesIn(candidate, area))) {
      for (const chord of operation.chords) {
        const shown = formatChord(chord);
        const other = seen.get(shown);
        if (other !== undefined && other !== operation.id) {
          problems.push(
            `${shown}: ${AREA_NAMES[area]}で、${other} と ${operation.id} の両方に付いています。どちらかのキーか、効く場所 (areas) を変えてください。`,
          );
        }
        seen.set(shown, operation.id);
      }
    }
  }
  for (const operation of operations) {
    const { produces } = operation;
    if (operation.chords.length > 0 && operation.areas.length === 0) {
      problems.push(`${operation.id}: キーがあるのに、効く場所 (areas) がありません。`);
    }
    if (produces.kind === "ui") {
      if (produces.reason.trim().length < 10) {
        problems.push(`${operation.id}: 画面だけの操作には、CLI に同じ操作が無い理由 (reason) を書いてください。`);
      }
    } else if (produces.kind === "file") {
      if (!Object.hasOwn(FILE_CLI, produces.action)) {
        problems.push(
          `${operation.id}: ファイル操作 ${produces.action} に、CLI の行がありません。src/logic/cliFiles.ts の FILE_CLI に足してください。`,
        );
      }
    } else if (produces.kind === "request") {
      const unnamed = produces.ops.filter((op) => !produces.cli.includes(`aoto --live ${subcommandOf(op)}`));
      if (produces.ops.length === 0 || unnamed.length > 0) {
        problems.push(
          `${operation.id}: 送る依頼 (${unnamed.join(", ") || "ops が書いていない"}) と同じことをする CLI の行を、cli に書いてください。`,
        );
      }
    } else {
      const unknown = produces.commands.filter((command) => !hasCliLine(command));
      if (produces.commands.length === 0 || unknown.length > 0) {
        problems.push(
          `${operation.id}: CLI の行が無い操作です (${unknown.join(", ") || "Command が書いていない"})。出す Command を commands に書き、その名前の Command があること (src/bindings/COMMANDS.ts)を確かめてください。画面だけの操作なら、kind を "ui" にして理由を書きます。`,
        );
      }
      if (produces.kind === "pointer" && (produces.how ?? "").trim().length < 5) {
        problems.push(`${operation.id}: キーの無い操作には、キーボードでの行き方 (how) を書いてください。`);
      }
    }
  }
  return problems;
}

/** 表の操作が出す Command の種類すべて。 */
export function registeredCommands(operations: readonly Operation[] = OPERATIONS): string[] {
  const commands = operations.flatMap(({ produces }) =>
    produces.kind === "actions" || produces.kind === "pointer" ? produces.commands : [],
  );
  return Array.from(new Set<string>(commands));
}

/** 表の操作が出すファイル操作すべて。 */
export function registeredFileActions(operations: readonly Operation[] = OPERATIONS): string[] {
  return operations.flatMap(({ produces }) => (produces.kind === "file" ? [produces.action] : []));
}
