// フロントエンドの lint 設定。`npm run lint` (oxlint + 型情報) が読む。
// 構造の決まり (どこに何を書くか) はここと lint/aoto-plugin.ts にあり、違反メッセージが直し方を示す。
import { defineConfig } from "oxlint";

interface RestrictedImport {
  group: string[];
  message: string;
  allowTypeImports?: boolean;
}

const TAURI: RestrictedImport = {
  group: ["@tauri-apps/**"],
  message:
    "Tauri に触るのは src/api.ts だけ。アプリへの依頼は src/api.ts の execute(Request) を通す (コンポーネントでは props の run(command) / runFile(action)。依頼は src/logic/request.ts で組み立て、見ていた文書と revision を添える)。新しい呼び出しが要るなら src/api.ts に関数を足す。",
};

const BINDINGS: RestrictedImport = {
  group: ["**/bindings/**"],
  message:
    "src/bindings/ は Rust から生成される (scripts/gen-types.sh)。直接 import せず、src/types.ts から import する (生成された型はすべてそこから出ている)。",
};

const API_VALUES: RestrictedImport = {
  group: ["**/api"],
  allowTypeImports: true,
  message:
    "src/api.ts の関数を呼べるのは src/hooks/ だけ (型の import は可)。コンポーネントは props の run(command) / runFile(action) を使い、src/logic/ の関数は必要なものを引数で受け取る。",
};

const UI_FROM_LOGIC: RestrictedImport = {
  group: ["react", "react-dom", "react/**", "react-dom/**", "**/hooks/**", "**/components/**"],
  message:
    "src/logic/ は React にも画面にも依存しない純粋な .ts だけを置く (単体テストしやすくするため)。React が要る処理は src/hooks/ か src/components/ に書き、そこから logic の関数を呼ぶ。",
};

const TIMER_MESSAGE =
  "タイマーは src/hooks/ の中だけで使う (後始末を忘れないよう、目的を名前にしたフックに閉じ込める)。ここでは src/hooks/ のフックを呼ぶか、無ければ 1 つ足す。";
const TIMERS = ["setTimeout", "setInterval", "setImmediate", "requestAnimationFrame", "requestIdleCallback"];
const timerGlobals = TIMERS.map((name) => ({ name, message: TIMER_MESSAGE }));
const timerProperties = ["window", "globalThis", "self"].flatMap((object) =>
  TIMERS.map((property) => ({ object, property, message: TIMER_MESSAGE })),
);

const MATH_IN_COMPONENT = {
  name: "Math",
  message:
    "計算をコンポーネントの中でしない。src/logic/ の .ts に関数を書き (例: src/logic/rollMath.ts)、単体テストを足して、ここではそれを呼ぶ。",
};

const DOM_IN_LOGIC = ["window", "document", "navigator", "localStorage", "sessionStorage", "fetch"].map((name) => ({
  name,
  message:
    "src/logic/ はブラウザにも依存しない。DOM から読んだ値 (座標など) は呼び出し側 (src/hooks/ か src/components/) が引数で渡す。",
}));

export default defineConfig({
  plugins: ["typescript", "react", "unicorn", "oxc", "import", "promise", "jsx-a11y", "vitest"],
  jsPlugins: ["./lint/aoto-plugin.ts"],
  options: { typeAware: true, reportUnusedDisableDirectives: "error" },
  // src/bindings/ と visual/scripts/ と src/test/rules/ は生成物なので検査しない (中身は CI が Rust と突き合わせる)。
  ignorePatterns: [
    "src/bindings/**",
    "src-tauri/**",
    "{dist,visual/dist,visual/report}/**",
    "visual/scripts/**",
    "src/test/rules/**",
  ],
  categories: { correctness: "error", suspicious: "error", pedantic: "error", perf: "error" },
  rules: {
    // --- このリポジトリの構造の決まり ---
    "no-restricted-imports": ["error", { patterns: [TAURI, BINDINGS] }],
    "no-restricted-globals": ["error", ...timerGlobals],
    "no-restricted-properties": ["error", ...timerProperties],
    "aoto/no-raw-effect": "error",
    "aoto/no-handwritten-binding-type": "error",
    "aoto/no-color-outside-css": "error",
    "aoto/no-key-listener": "error",
    "aoto/no-hand-table": "error",
    "aoto/same-needs-test": "error",
    "aoto/no-raw-drag": "error",
    "aoto/no-raw-input": "error",
    "aoto/no-broken-text": "error",
    "aoto/button-needs-operation": "error",
    "aoto/disable-needs-description": "error",
    "unicorn/no-abusive-eslint-disable": "error",
    "no-console": "error",
    "no-alert": "error",

    // --- 型の抜け道をふさぐ ---
    "typescript/no-explicit-any": "error",
    "typescript/no-non-null-assertion": "error",
    "typescript/consistent-type-assertions": ["error", { assertionStyle: "never" }],
    "typescript/ban-ts-comment": [
      "error",
      {
        "ts-ignore": true,
        "ts-nocheck": true,
        "ts-expect-error": "allow-with-description",
        minimumDescriptionLength: 10,
      },
    ],
    "typescript/no-unnecessary-condition": "error",
    "typescript/prefer-optional-chain": "error",
    "typescript/no-dynamic-delete": "error",
    "typescript/no-empty-object-type": "error",
    "typescript/no-invalid-void-type": "error",
    "typescript/no-namespace": "error",
    "typescript/no-require-imports": "error",
    "typescript/use-unknown-in-catch-callback-variable": "error",
    "typescript/no-import-type-side-effects": "error",

    // --- 書き方をそろえる (typescript-eslint の stylistic 相当) ---
    "typescript/adjacent-overload-signatures": "error",
    "typescript/array-type": "error",
    "typescript/class-literal-property-style": "error",
    "typescript/consistent-generic-constructors": "error",
    "typescript/consistent-indexed-object-style": "error",
    "typescript/consistent-type-definitions": "error",
    "typescript/consistent-type-exports": "error",
    "typescript/consistent-type-imports": "error",
    "typescript/dot-notation": "error",
    "typescript/no-inferrable-types": "error",
    "typescript/prefer-find": "error",
    "typescript/prefer-for-of": "error",
    "typescript/prefer-function-type": "error",
    "typescript/prefer-reduce-type-parameter": "error",
    "typescript/prefer-regexp-exec": "error",
    "typescript/prefer-return-this-type": "error",
    "typescript/prefer-string-starts-ends-with": "error",
    "typescript/unified-signatures": "error",
    "prefer-const": "error",
    "prefer-template": "error",
    "no-param-reassign": "error",
    "no-nested-ternary": "error",
    "import/no-cycle": "error",
    "import/no-duplicates": "error",
    "react/self-closing-comp": "error",
    "vitest/no-identical-title": "error",
    // expect の 2 つめの引数は、失敗したときに直し方を伝えるメッセージ。
    "vitest/valid-expect": ["error", { maxArgs: 2 }],

    // --- 大きさの上限 (コンポーネントを薄く保つ) ---
    "max-lines-per-function": ["error", { max: 100, skipBlankLines: true, skipComments: true }],
    "max-lines": ["error", { max: 200, skipBlankLines: true, skipComments: true }],

    // --- 使わないルール ---
    // JSX は react-jsx (自動ランタイム) で変換するので、React を import しなくてよい。
    "react/react-in-jsx-scope": "off",
    // 生成された型 (src/bindings/) が readonly ではないので、引数だけ readonly にはできない。
    "typescript/prefer-readonly-parameter-types": "off",
    // CSS の import は副作用のためのもの。
    "import/no-unassigned-import": ["error", { allow: ["**/*.css"] }],
  },
  overrides: [
    {
      // Tauri に触ってよい唯一の場所。
      files: ["src/api.ts"],
      rules: { "no-restricted-imports": ["error", { patterns: [BINDINGS] }] },
    },
    {
      // 生成された型と、生成されたパラメータの表の、唯一の入口。
      files: ["src/types.ts", "src/parameters.ts"],
      rules: { "no-restricted-imports": ["error", { patterns: [TAURI] }] },
    },
    {
      // effect とタイマーを書いてよい唯一の場所。
      files: ["src/hooks/**"],
      rules: {
        "aoto/no-raw-effect": "off",
        "aoto/no-position-identity": "error",
        "no-restricted-globals": "off",
        "no-restricted-properties": "off",
      },
    },
    {
      // コンポーネントは薄く: API を直接呼ばない。計算・整形・Command の組み立ては src/logic/ に置く。
      files: ["src/**/*.tsx"],
      rules: {
        "no-restricted-imports": ["error", { patterns: [TAURI, BINDINGS, API_VALUES] }],
        "no-restricted-globals": ["error", ...timerGlobals, MATH_IN_COMPONENT],
        "aoto/no-command-literal-in-component": "error",
        "aoto/no-formatting-in-component": "error",
        "aoto/no-position-identity": "error",
      },
    },
    // キーのリスナーがある、ただ 1 つの場所: 押したことを操作に当てる 1 つと、Option を放したことを途中のドラッグに伝える 1 つ。
    { files: ["src/hooks/useKeyboard.ts"], rules: { "aoto/no-key-listener": ["error", { max: 2 }] } },
    // 1 つの場所だけに書くもの: ポインターの動きを聞く、文字を打つ欄を描く、`<button>` を描く。
    { files: ["src/hooks/usePointerHold.ts"], rules: { "aoto/no-raw-drag": "off" } },
    { files: ["src/components/TextFields.tsx"], rules: { "aoto/no-raw-input": "off" } },
    { files: ["src/components/OpButton.tsx"], rules: { "aoto/button-needs-operation": "off" } },
    {
      // 純粋なロジック: React・画面・ブラウザ・API のどれにも依存しない。
      files: ["src/logic/**"],
      rules: {
        "no-restricted-imports": ["error", { patterns: [TAURI, BINDINGS, API_VALUES, UI_FROM_LOGIC] }],
        "no-restricted-globals": ["error", ...timerGlobals, ...DOM_IN_LOGIC],
      },
    },
    {
      // テストは期待する Command や色の文字列をそのまま書き、API を差し替えるために import する。
      files: ["**/*.test.ts", "**/*.test.tsx", "src/test/**"],
      rules: {
        "no-restricted-imports": ["error", { patterns: [TAURI, BINDINGS] }],
        "aoto/no-command-literal-in-component": "off",
        "aoto/no-formatting-in-component": "off",
        "aoto/no-color-outside-css": "off",
        "max-lines-per-function": "off",
      },
    },
    {
      // エンジンの答えの表 (画面の式の答え合わせ) と、断られる理由の見本の、唯一の入口。アプリには入れないので、src/test/ に置く。
      files: ["src/test/{eqResponse,sampleRegions,clipRegions,warpRooms,lfoSwings,macroReaches,songCuts,refusals}.ts"],
      rules: { "no-restricted-imports": ["error", { patterns: [TAURI] }] },
    },
    {
      // 片づけ忘れを数えて、残したテストを落とす。
      files: ["src/test/leaks.ts", "src/test/setup.ts"],
      rules: { "no-restricted-properties": "off", "aoto/no-key-listener": "off", "vitest/no-standalone-expect": "off" },
    },
    {
      // React が始めようとしている仕事を数えて、テストに待たせる。
      files: ["src/test/reactWork.ts", "src/test/reactWork.test.ts"],
      rules: { "no-restricted-properties": "off", "no-restricted-globals": "off" },
    },
    {
      // ブラウザを動かすテスト (Playwright)。操作は 1 つずつ順に行い、結果を待ってから次へ進む。
      files: ["visual/**/*.spec.ts", "visual/map{Keys,Chain,Lane,Lfo,Overlays,Panel,Presets,Session,Surveys,Warp}.ts"],
      rules: { "no-await-in-loop": "off", "max-lines-per-function": "off" },
    },
    {
      // ルールのテストは RuleTester が describe / it を組み立て、検証も RuleTester の中で行う。
      files: ["lint/**/*.test.ts"],
      rules: { "vitest/valid-title": "off", "vitest/valid-describe-callback": "off", "vitest/expect-expect": "off" },
    },
  ],
});
