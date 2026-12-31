// Blueprint テーマの決まりを、描かれた結果 (computed style) で確かめる。
// stylelint と oxlint はソースの書き方を見る。ここでは、実際に画面に出た要素がどうなったかを見る。
import type { Page } from "@playwright/test";

export const DESIGN_MESSAGE = [
  "Blueprint テーマの決まりに合わない要素があります (下の一覧)。apps/desktop/src/styles/ の CSS を直してください。",
  "  角丸: border-radius は 0 だけ。ブラウザ既定の角丸が出る要素 (button, select, input) には `border-radius: 0` を書く。",
  "  フォント: font-family は :root だけで決める。ブラウザ既定のフォントになる要素 (button, select, input) には `font: inherit` を書く。",
  "  名前: 使う人の付けた名前は、付けたとおりに見せる。名前を入れる要素に class `fit` を付けるか、text-transform: none を書く。",
  "  色: :root の CSS 変数 (var(--名前)) だけを使う。ブラウザ既定の色が出る要素には、変数で色を書く。",
].join("\n");

/** `script` の中の名前 (トラック・シーン・クリップ・ラックのチェーン・マクロなど) のうち、大文字にすると変わるもの。断りの理由の `name` は、種類の名前。 */
export function namesIn(script: unknown): string[] {
  const names = new Set<string>();
  JSON.stringify(script, (field, value: unknown) => {
    if (field === "why" || field === "app") return null;
    if (field === "name" && typeof value === "string" && value !== value.toUpperCase()) names.add(value);
    return value;
  });
  return Array.from(names);
}

/** 決まりに合わない要素を「どの要素の何がどうなっているか」の文にして返す。無ければ空。`names` は、使う人の付けた名前。 */
export function designProblems(page: Page, names: readonly string[]): Promise<string[]> {
  return page.evaluate((typed) => {
    const COLOR = /rgba?\([^)]*\)/gu;
    const SIDES = ["Top", "Right", "Bottom", "Left"] as const;
    const CORNERS = ["TopLeft", "TopRight", "BottomRight", "BottomLeft"] as const;

    const variables = Array.from(document.styleSheets)
      .flatMap((sheet) => Array.from(sheet.cssRules))
      .filter((rule) => rule instanceof CSSStyleRule && rule.selectorText === ":root")
      .flatMap((rule) => (rule instanceof CSSStyleRule ? Array.from(rule.style) : []))
      .filter((property) => property.startsWith("--"));
    const probe = document.createElement("span");
    document.body.append(probe);
    /** 使ってよい色 (computed style での書き方)。変数のほかは、透明だけ。 */
    const palette = new Set<string>();
    for (const value of ["transparent", ...variables.map((variable) => `var(${variable})`)]) {
      probe.style.color = value;
      palette.add(getComputedStyle(probe).color);
    }
    probe.remove();

    const uiFont = getComputedStyle(document.documentElement).fontFamily;
    const problems = new Set<string>();
    for (const element of document.body.querySelectorAll("*")) {
      const style = getComputedStyle(element);
      const classes = element.classList.length > 0 ? `.${Array.from(element.classList).join(".")}` : "";
      const who = `<${element.tagName.toLowerCase()}${classes}>`;
      const colors: [string, string][] = [
        ["color", style.color],
        ["background-color", style.backgroundColor],
        ...SIDES.filter((side) => style[`border${side}Width`] !== "0px").map((side): [string, string] => [
          `border-${side.toLowerCase()}-color`,
          style[`border${side}Color`],
        ]),
        ...(style.outlineStyle === "none" ? [] : [["outline-color", style.outlineColor] satisfies [string, string]]),
        ...[style.backgroundImage, style.boxShadow, style.textShadow].flatMap((value) =>
          (value.match(COLOR) ?? []).map((color): [string, string] => ["background-image / shadow", color]),
        ),
      ];
      for (const [property, color] of colors) {
        if (!palette.has(color)) problems.add(`色: ${who} の ${property} が ${color} (:root の変数に無い色)`);
      }
      for (const corner of CORNERS) {
        const radius = style[`border${corner}Radius`];
        if (radius !== "0px") problems.add(`角丸: ${who} の border-radius が ${radius}`);
      }
      const own = Array.from(element.childNodes, (node) => (node instanceof Text ? node.data : "")).join("");
      if (style.textTransform !== "none" && typed.some((name) => own.includes(name)))
        problems.add(`名前: ${who} の「${own}」が ${style.textTransform} で描かれている`);
      if (style.fontFamily !== uiFont) problems.add(`フォント: ${who} の font-family が ${style.fontFamily}`);
    }
    return Array.from(problems);
  }, names);
}

// 最小の窓でも、主な部品がスクロールなしで見えていること (見えるはずのものは、状態ごとに visual/shots.ts の `seen` に書く)。
// layoutGuard.ts が見るのは「スクロールすれば見える」まで。あることに気づけるかどうかは、ここで見る。
export const ROOM_MESSAGE = [
  "スクロールしないと見えない部品があります (下の一覧)。下の欄に残る高さが足りません。",
  "  apps/desktop/src/styles.css の帯の高さ (--strip-h と --strip-folded-h) と、帯をたたむ窓の高さ (src/hooks/useStripFold.ts) を確かめてください。",
].join("\n");

/** `seen` のうち、数が違うものと、全体が見えていないもの。 */
export function hiddenParts(page: Page, seen: Readonly<Record<string, number>>): Promise<string[]> {
  return page.evaluate((parts) => {
    const problems: string[] = [];
    for (const [selector, count] of Object.entries(parts)) {
      const found = Array.from(document.querySelectorAll(selector));
      if (found.length < count) problems.push(`${selector}: ${count} 個のはずが、${found.length} 個`);
      for (const element of found) {
        const box = element.getBoundingClientRect();
        let [top, bottom] = [0, innerHeight];
        for (let around = element.parentElement; around !== null; around = around.parentElement) {
          if (getComputedStyle(around).overflowY === "visible") continue;
          const edge = around.getBoundingClientRect();
          [top, bottom] = [Math.max(top, edge.top), Math.min(bottom, edge.bottom)];
        }
        const cut = Math.max(top - box.top, box.bottom - bottom);
        const label = element.getAttribute("aria-label") ?? selector;
        if (cut > 0) problems.push(`${label}: ${Math.ceil(cut)}px 隠れている`);
      }
    }
    return problems;
  }, seen);
}
