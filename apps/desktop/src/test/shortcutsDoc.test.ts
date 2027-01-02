// docs/shortcuts.md は、キーの登録簿 (src/logic/keymap.ts) から作る。手で書き換えない。
import { join } from "node:path";
import { expect, test } from "vitest";
import { BY_CHARACTER } from "../logic/keyChange";
import { shortcutMarkdown } from "../logic/keyHelp";
import { OPERATIONS } from "../logic/keymap";
import { SRC } from "./sources";

const DOC = [
  "# ショートカット",
  "",
  "<!-- 生成物。手で書き換えない。apps/desktop/src/logic/keymap.ts の表を変えて、apps/desktop で `npx vitest run src/test/shortcutsDoc.test.ts -u` を実行すると、作り直される。 -->",
  "",
  "画面の操作と、そのキー。キーの無い操作は、キーボードでの行き方を書いてある。どの操作も、右の CLI で同じことができる",
  "(`—` は、画面の中だけで終わる操作)。アプリの中では、下の帯の `Keys` か ⌘/ で同じ一覧が出る。",
  "",
  "- 入力欄・選択欄にフォーカスがあるあいだ、文字のキー・Space・Delete・矢印・⌘Z は、その欄のもの (ショートカットにならない)。",
  `- ${BY_CHARACTER}`,
  "- 日本語入力などの変換中のキーは、ショートカットにならない。",
  "- ボタンにフォーカスがあるあいだ、Space と Enter は、そのボタンを押す。ノートの上の Space は、再生と停止 (選ぶのは Enter)。",
  "- 曲の画面の下の欄は、クリップか、曲の時間の線の、どちらか 1 つのもの。A で線が開き、もう 1 度 A か、配置で Enter かダブルクリックで、クリップに戻る。",
  "- ダイアログが出ているあいだは、ダイアログのキー (Tab、Esc、Enter) だけが効く。",
  "",
  shortcutMarkdown(OPERATIONS),
  "",
].join("\n");

test("docs/shortcuts.md is the table generated from the registry", async () => {
  await expect(
    DOC,
    "docs/shortcuts.md が、キーの登録簿 (src/logic/keymap.ts) と違います。手で書き換えず、apps/desktop で `npx vitest run src/test/shortcutsDoc.test.ts -u` を実行して作り直し、差分をコミットしてください。",
  ).toMatchFileSnapshot(join(SRC, "../../../docs/shortcuts.md"));
});
