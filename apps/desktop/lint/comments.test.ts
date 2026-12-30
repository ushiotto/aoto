// aoto/same-needs-test: 「Rust と同じ」と言うコメントは、確かめるテストを言う。
import { RuleTester } from "oxlint/plugins-dev";
import { describe, it } from "vitest";
import { sameNeedsTest } from "./comments";

RuleTester.describe = (name, run) => {
  describe(name, run);
};
RuleTester.it = (name, run) => {
  it(name, run);
};

const there = new Set(["swing.test.ts", "crates/aoto-engine/tests/notes.rs"]);
const unnamed = [{ messageId: "unnamed" }];

new RuleTester({ languageOptions: { sourceType: "module", parserOptions: { lang: "ts" } } }).run(
  "same-needs-test",
  sameNeedsTest((name) => there.has(name)),
  {
    valid: [
      { code: "// Rust の式と同じ。\nconst a = 1;", filename: "/x/src/test/fixture.ts" },
      { code: "// Rust の式と同じ。\nconst a = 1;", filename: "/x/src/logic/a.test.ts" },
      "// 式は Rust の `Lfo::at` と同じ (答え合わせ: src/logic/swing.test.ts)。\nconst a = 1;",
      "// エンジンと同じ条件。\n// 確かめるのは crates/aoto-engine/tests/notes.rs。\nconst a = 1;",
      "/**\n * Rust の表の写し。\n * swing.test.ts が突き合わせる。\n */\nconst a = 1;",
      "// CLI の書き方と同じ。\nconst a = 1;",
      "// 決めるのは Rust。隣の欄と同じ幅。\nconst a = 1;",
      "// 同じ合言葉の書き換えは、履歴の 1 段になる (crates/aoto-core/src/history.rs)。\nconst a = 1;",
    ],
    invalid: [
      { code: "// 決まりは aoto-core の exits.rs と同じ。\nconst a = 1;", errors: unnamed },
      { code: "/** 終わりより後ろは、折り返さない (エンジンと同じ)。 */\nconst a = 1;", errors: unnamed },
      { code: "// 式は、Rust の `Lfo::at` と\n// 同じ。\nconst a = 1;", errors: unnamed },
      { code: "// Rust の式の写し。\n\n// swing.test.ts\nconst a = 1;", errors: unnamed },
      {
        code: "// Rust の `Lfo::at` と同じ (答え合わせ: old.test.ts)。\nconst a = 1;",
        errors: [{ messageId: "gone", data: { name: "old.test.ts" } }],
      },
    ],
  },
);
