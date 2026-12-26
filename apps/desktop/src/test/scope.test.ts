// 画面の状態と操作の「届く範囲」の決まり。型と lint では見られないものを、ソースを読んで検査する。
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { guiSources, SRC } from "./sources";

const sources = guiSources();
const app = readFileSync(join(SRC, "App.tsx"), "utf8");

/** `text` が import している先 (`from "..."` の中身)。 */
const importsOf = (text: string) => Array.from(text.matchAll(/from "([^"]+)"/gu), (match) => match[1] ?? "");

/** src/components/ の外で、コンポーネントを import しているファイル (App.tsx は下で別に見る)。 */
const componentsOutsideTheDocument = sources
  .filter(({ path }) => !path.startsWith("components/") && path !== "App.tsx")
  .filter(({ text }) => importsOf(text).some((from) => from.includes("components/")))
  .map(({ path }) => path);

/** 生成された `Command` (番号でも対象を指せる) を、型として持ち込んでよい場所。 */
const MAY_READ_ANY_COMMAND = new Set([
  // CLI から来た依頼も行にする (番号で指されていてよい)。
  "logic/cli.ts",
  // `ScreenCommand` を、生成された型から作る。
  "logic/action.ts",
  // variant の名前の表 (Command を組み立てない)。
  "cliOnly.ts",
  "logic/cliOrder.ts",
]);
const importsAnyCommand = sources
  .filter(({ path }) => !MAY_READ_ANY_COMMAND.has(path))
  .filter(({ text }) => /import (?:type )?\{[^}]*\bCommand\b[^}]*\} from "[^"]*(?:types|bindings[^"]*)"/u.test(text))
  .map(({ path }) => path);

const appComponents = importsOf(app).filter((from) => from.includes("components/"));
const appElements = Array.from(app.matchAll(/<([A-Z]\w*)/gu), (match) => match[1]);
const appState = importsOf(app).filter((from) => from === "react" || from.includes("hooks/"));

// レビュー (#86): 文書 A で出した削除の確認・書きかけの名前が、CLI が文書 B を開いたあとも残り、B の同じ ID に当たった。
test("every component lives under the document: its local state cannot outlive the document", () => {
  const fix = [
    "画面の部品は、どれも <Workspace key={view.document}> の下に置いてください (src/App.tsx)。",
    "部品が useState / useRef で持つ編集中の状態 (確認、入力の途中、ドラッグ) は、文書が替わると key が変わって必ず消えます。",
    "文書をまたいで残したい状態は、部品に持たせず、src/logic/session.ts の SessionState に入れて、",
    "文書が替わったときにどうなるかを sessionReducer に書いてください (例: selected は、別の文書になったら null)。",
  ].join("\n");
  expect(appComponents, `src/App.tsx が描いてよい部品は Workspace だけです。\n${fix}`).toEqual([
    "./components/Workspace",
  ]);
  expect(app, `Workspace の key は、文書の名前 (view.document) です。\n${fix}`).toMatch(
    /<Workspace key=\{view\.document\} /u,
  );
  expect(appElements, `src/App.tsx が描いてよい部品は Workspace だけです。\n${fix}`).toEqual(["Workspace"]);
  expect(
    appState,
    `src/App.tsx が使ってよいフックは useSession だけです (文書の外に、ほかの状態を持たない)。\n${fix}`,
  ).toEqual(["./hooks/useSession"]);
  expect(
    componentsOutsideTheDocument,
    `部品を import してよいのは、部品 (src/components/) と src/App.tsx だけです。\n${fix}`,
  ).toEqual([]);
});

// レビュー (#86): 「番号で指さない」は lint (名前の表) で見ていた。型にして、書けなくする。
test("the screen builds its commands as ScreenCommand, which cannot address by position", () => {
  expect(
    importsAnyCommand,
    [
      `生成された Command 型を使っている画面のコードがあります: ${importsAnyCommand.join(", ")}。`,
      "画面が組み立てる Command の型は、src/logic/action.ts の ScreenCommand (対象を ID でしか指せない) です。",
      "いまの値から決まる操作 (＋ / −、足す) は Intent にして、run に渡してください (例: src/logic/trackCommands.ts の stepTempo)。",
    ].join("\n"),
  ).toEqual([]);
});
