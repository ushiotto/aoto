// 見た目 (CSS と書体) の置き方の決まり。色と角丸は stylelint が見る。
import { readFileSync } from "node:fs";
import { join } from "node:path";
import stylelint from "stylelint";
import { expect, test } from "vitest";
import { listSources, SRC } from "./sources";

const files = listSources();
const read = (path: string) => readFileSync(join(SRC, path), "utf8");

const css = read("styles.css");
/** 画面の部分ごとの見た目。書体と、色や寸法の変数は、src/styles.css だけが持つ。 */
const PANELS = "styles/index.css";
const panels = files.filter((path) => path.startsWith("styles/") && path !== PANELS);
const panelOrder = Array.from(
  read(PANELS).matchAll(/^@import url\("\.\/(\w+\.css)"\);$/gmu),
  (match) => `styles/${match[1]}`,
);
/** 1 つの CSS のファイルの行数の上限。 */
const MOST_CSS_LINES = 600;
const longCss = files.filter((path) => path.endsWith(".css") && read(path).split("\n").length > MOST_CSS_LINES);
const borrowing = panels.filter((path) => /@import|@font-face|url\(/u.test(read(path)));
/** styles.css が url() で読むもの。 */
const cssUrls = Array.from(css.matchAll(/url\(\s*["']?([^"')]+)["']?\s*\)/gu), (match) => match[1] ?? "");
const fontFiles = files.filter((path) => path.endsWith(".woff2"));
const unusedFonts = fontFiles.filter((path) => !cssUrls.includes(`./${path}`));
const notBundled = cssUrls.filter((url) => !url.startsWith("./") || !files.includes(url.slice(2)));
/** :root の font-family の先頭 (画面の文字に使われる書体)。 */
const uiFont = /:root\s*\{[^}]*?font-family:\s*"([^"]+)"/u.exec(css)?.[1];
const fontFaces = new Set(
  Array.from(css.matchAll(/@font-face\s*\{[^}]*?font-family:\s*"([^"]+)"/gu), (match) => match[1]),
);
const uiFontIsBundled = uiFont !== undefined && fontFaces.has(uiFont);
const hasLicence =
  files.includes("assets/fonts/OFL.txt") && read("assets/fonts/OFL.txt").includes("SIL OPEN FONT LICENSE");

/** 画面が読む順の、CSS の全部。 */
const parts = ["styles.css", ...panelOrder].map((path) => ({ path, text: read(path) }));
/** つないだ全文の `line` 行目がある、もとのファイルと行。 */
const placeOf = (line: number) => {
  let before = 0;
  for (const { path, text } of parts) {
    const lines = text.split("\n").length - 1;
    if (line <= before + lines) return `${path}:${line - before}`;
    before += lines;
  }
  return `${line}`;
};

test("the look of every part is loaded once, in the order of src/styles/index.css", () => {
  expect(
    panelOrder.toSorted(),
    "src/styles/ の CSS は、どれも src/styles/index.css から 1 度だけ @import してください。あとに読むものが勝つので、並びは見た目の一部です。",
  ).toEqual(panels.toSorted());
  expect(
    borrowing,
    `画面の部分の CSS が、ほかのファイルを読んでいます: ${borrowing.join(", ")}。書体は src/styles.css に、読む順は src/styles/index.css に書いてください。`,
  ).toEqual([]);
});

test("no two stylesheets style the same selector against each other", async () => {
  // 1 つずつの stylelint は、ファイルをまたいだ重なりを見ない。読む順につないだ全文を、同じ 2 つの決まりで見る。
  const { results } = await stylelint.lint({
    code: parts.map(({ text }) => text).join(""),
    config: { rules: { "no-duplicate-selectors": true, "no-descending-specificity": true } },
  });
  const clashes = results.flatMap(({ warnings }) => warnings.map(({ line, text }) => `src/${placeOf(line)} ${text}`));
  expect(
    clashes,
    "同じセレクターを 2 か所に書くか、弱いセレクターを強いもののあとに書いています (first used の行は、つないだ全文の行)。もとの場所の宣言に足してください。",
  ).toEqual([]);
});

test("no stylesheet grows without end", () => {
  expect(
    longCss,
    `${MOST_CSS_LINES} 行を超えた CSS があります: ${longCss.join(", ")}。画面の部分ごとに src/styles/ のファイルを分け、src/styles/index.css の、いまと同じ順のところに足してください。`,
  ).toEqual([]);
});

test("the UI font is bundled with the app and never fetched over the network", () => {
  expect(
    notBundled,
    `src/styles.css が、アプリに入っていないものを url() で読んでいます: ${notBundled.join(", ")}。実行時にネットワークから取らない。ファイルを src/assets/ に置き、url("./assets/...") と相対パスで書いてください。`,
  ).toEqual([]);
  expect(
    uiFontIsBundled,
    `画面の書体 (:root の font-family の先頭: ${uiFont}) に @font-face がありません。src/styles.css に @font-face を書き、src/assets/fonts/ の woff2 を読ませてください (OS に入っている書体には頼らない)。`,
  ).toBe(true);
  expect(
    unusedFonts,
    `どこからも読まれていない書体のファイルがあります: ${unusedFonts.join(", ")}。src/styles.css の @font-face で使うか、消してください。`,
  ).toEqual([]);
});

test("bundled fonts come with their licence", () => {
  expect(fontFiles.length, "src/assets/fonts/ に書体 (woff2) がありません。").toBeGreaterThan(0);
  expect(
    hasLicence,
    "書体を配るにはライセンスの全文が要ります。SIL Open Font License の全文 (著作権表示つき) を src/assets/fonts/OFL.txt に置いてください。",
  ).toBe(true);
});
