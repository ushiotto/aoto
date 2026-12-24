// CSS の lint 設定。Blueprint テーマの決まり (色は CSS 変数だけ、角丸なし) をここで検査する。

const COLOR_MESSAGE =
  "色を直接書かない。src/styles.css の :root にある CSS 変数を var(--名前) で使う。新しい色が要るなら :root に変数を 1 つ足す (色の値を書いてよいのは `--名前:` の宣言だけ)。";
const RADIUS_MESSAGE =
  "Blueprint テーマに角丸は無い。border-radius は書かない (ブラウザ既定の角丸を消す `border-radius: 0` だけ可)。";
const VARIABLE_MESSAGE =
  "CSS 変数 (--名前) を宣言できるのは src/styles.css の :root だけ。テーマの値はそこに足し、ほかの場所では var(--名前) で使う。";

/** 色の値 (#rgb、rgb()、hsl() など)。 */
const COLOR_VALUES = [/#[0-9a-f]{3,8}\b/iu, /\b(rgba?|hsla?|hwb|lab|lch|oklab|oklch|color|color-mix)\(/iu];

/** @type {import("stylelint").Config} */
export default {
  extends: ["stylelint-config-standard"],
  ignoreFiles: ["dist/**", "src-tauri/**", "node_modules/**", "visual/dist/**", "visual/report/**"],
  reportDescriptionlessDisables: true,
  reportInvalidScopeDisables: true,
  reportNeedlessDisables: true,
  reportUnscopedDisables: true,
  rules: {
    // CSS 変数の宣言 (`--名前: 値`) 以外では、色の値を書けない。
    "declaration-property-value-disallowed-list": [{ "/^(?!--)/": COLOR_VALUES }, { message: COLOR_MESSAGE }],
    "color-named": ["never", { message: COLOR_MESSAGE }],
    "declaration-property-value-allowed-list": [{ "/radius/": ["0"] }, { message: RADIUS_MESSAGE }],
    // CSS 変数を宣言できるのは :root だけ。別のセレクターで色の変数を作って決まりをすり抜けられないようにする。
    "rule-selector-property-disallowed-list": [{ "/^(?!:root$)/": ["/^--/"] }, { message: VARIABLE_MESSAGE }],
    // アプリは macOS の WKWebView で動く。user-select と appearance は -webkit- 付きも要る。
    "property-no-vendor-prefix": [true, { ignoreProperties: ["/user-select$/", "/appearance$/"] }],
    "property-disallowed-list": [["/^--/"], { message: VARIABLE_MESSAGE }],
  },
  overrides: [
    {
      // テーマの変数を持つのは src/styles.css だけ。
      files: ["src/styles.css"],
      rules: { "property-disallowed-list": null },
    },
  ],
};
