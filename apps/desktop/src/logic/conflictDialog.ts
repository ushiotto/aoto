// 保存の競合 (src/logic/conflict.ts) の、いまの段で出すダイアログの中身。React に依存しない。
import type { FileIdentity } from "../types";
import { fileName } from "./cli";
import type { DialogButton, DialogView } from "./closeDialog";
import type { ConflictChoice, ConflictState, Situation } from "./conflict";
import { formatBytes } from "./recoveryDialog";

/** 版の見分けに出す、指紋の先頭の桁数。 */
const SHOWN_DIGITS = 12;

const versionText = (found: FileIdentity): string =>
  `ディスクにある版: ${formatBytes(found.bytes)} (sha256 ${found.sha256.slice(0, SHOWN_DIGITS)}…)`;

function titleOf({ own, found, again }: Situation): string {
  if (again) return "確かめているあいだに、ファイルがまた変わりました";
  if (found === null) return "開いていたファイルがありません";
  return own ? "ファイルが、ほかで書き換えられています" : "保存先に、もうファイルがあります";
}

function linesOf({ own, found, path }: Situation): string[] {
  const nothing = "まだ何も書いていません。";
  if (found === null) return [path, `ファイルが消えたか、移されています。${nothing}別の場所に保存できます。`];
  return own
    ? [path, versionText(found), `開いたあとか、最後に保存したあとに、ほかで保存されています。${nothing}`]
    : [path, versionText(found), `このファイルは、いま開いているプロジェクトのものではありません。${nothing}`];
}

/** 選べること。既定 (Enter) は、何も失わない「別の場所に保存」。 */
function buttonsOf({ own, found, renewed }: Situation): DialogButton<ConflictChoice>[] {
  return [
    { choice: "elsewhere", label: "別の場所に保存…", primary: true },
    ...(own && found !== null ? [{ choice: "reopen", label: "ディスクの版を開き直す", primary: false } as const] : []),
    ...(found === null
      ? []
      : [
          {
            choice: "overwrite",
            label: renewed ? "この版を置き換える…" : "この版を置き換える",
            primary: false,
          } as const,
        ]),
    { choice: "cancel", label: "キャンセル", primary: false },
  ];
}

const WORKING = {
  overwriting: "置き換えています…",
  saving: "別の場所に保存しています…",
  reopening: "開き直しています…",
} as const;

/** いまの段で出すダイアログ。出さなければ null。Escape は、いつも「やめる」(ボタンがあるあいだ)。 */
export function conflictDialog(state: ConflictState): DialogView<ConflictChoice> | null {
  switch (state.phase) {
    case "idle":
      return null;
    case "choose":
      return {
        title: titleOf(state.at),
        lines: linesOf(state.at),
        error: state.error,
        buttons: buttonsOf(state.at),
        escape: "cancel",
      };
    case "replace":
      return {
        title: "新しい版を置き換えますか?",
        lines: [
          state.at.path,
          ...(state.at.found === null ? [] : [versionText(state.at.found)]),
          "この版は失われます。元には戻せません。",
        ],
        error: null,
        buttons: [
          { choice: "overwrite_renewed", label: "新しい版を置き換える", primary: false, apart: true },
          { choice: "cancel", label: "戻る", primary: true },
        ],
        escape: "cancel",
      };
    case "reopen":
      return {
        title: "保存していない編集を捨てて、開き直しますか?",
        lines: [
          `${fileName(state.at.path)} の、ディスクにある版を開きます。`,
          "いまの画面の、保存していない編集は失われます。元には戻せません。",
        ],
        error: null,
        buttons: [
          { choice: "cancel", label: "戻る", primary: true },
          { choice: "reopen_discard", label: "編集を捨てて開き直す", primary: false },
        ],
        escape: "cancel",
      };
    case "working":
      return { title: WORKING[state.doing], lines: [], error: null, buttons: [], escape: null };
    default:
      return state satisfies never;
  }
}
