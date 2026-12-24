// Blueprint テーマの決まりを、描かれた結果 (computed style) で確かめる。
// stylelint と oxlint はソースの書き方を見る。ここでは、実際に画面に出た要素がどうなったかを見る。
import type { Page } from "@playwright/test";

export const DESIGN_MESSAGE = [
  "Blueprint テーマの決まりに合わない要素があります (下の一覧)。apps/desktop/src/styles.css を直してください。",
  "  角丸: border-radius は 0 だけ。ブラウザ既定の角丸が出る要素 (button, select, input) には `border-radius: 0` を書く。",
  "  フォント: font-family は :root だけで決める。ブラウザ既定のフォントになる要素 (button, select, input) には `font: inherit` を書く。",
  "  色: :root の CSS 変数 (var(--名前)) だけを使う。ブラウザ既定の色が出る要素には、変数で色を書く。",
].join("\n");

/** 決まりに合わない要素を「どの要素の何がどうなっているか」の文にして返す。無ければ空。 */
export function designProblems(page: Page): Promise<string[]> {
  return page.evaluate(() => {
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
      if (style.fontFamily !== uiFont) problems.add(`フォント: ${who} の font-family が ${style.fontFamily}`);
    }
    return Array.from(problems);
  });
}
