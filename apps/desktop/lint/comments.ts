// コメントの決まり (lint/aoto-plugin.ts が登録する)。
//
// - aoto/disable-needs-description: ルールを止めるコメントには、理由を書く。
// - aoto/same-needs-test: 「Rust と同じ」と書くコメントは、それを確かめるテストの名前も書く。書いた日には同じでも、Rust の側だけが
//   変われば、違ったまま、だれも気づかない。
import { defineRule } from "@oxlint/plugins";

const DISABLE_DIRECTIVE = /^\s*(?:eslint|oxlint)-disable(?:-next-line|-line)?\b/u;
const DIRECTIVE_REASON = /\s--\s+\S/u;

export const disableNeedsDescription = defineRule({
  meta: {
    type: "problem",
    schema: [],
    messages: {
      missing:
        "ルールを止めるコメントには理由を書く: `// oxlint-disable-next-line <ルール名> -- <なぜここでは正しいのか>`。理由が書けないなら、止めずにコードを直す。",
    },
  },
  create(context) {
    return {
      Program() {
        for (const comment of context.sourceCode.getAllComments()) {
          if (DISABLE_DIRECTIVE.test(comment.value) && !DIRECTIVE_REASON.test(comment.value)) {
            context.report({ loc: comment.loc, messageId: "missing" });
          }
        }
      },
    };
  },
});

const RUST = /\bRust\b|\.rs\b|aoto[-_](?:core|engine|app)\b|エンジン/u;
const CLAIM = /[とも]同じ|写し|が正で/u;
/** アプリに入らないファイル: テストと、その道具と、ルール。 */
const ASIDE = /\/src\/test\/|\/lint\/|\.(?:test|spec)\.tsx?$/u;
const TEST = /[\w-]+\.(?:test|spec)\.tsx?\b|crates\/[\w-]+\/tests\/[\w/-]+\.rs\b/gu;

interface Comment {
  type: string;
  value: string;
  loc: { start: { line: number }; end: { line: number } };
}

/** 続けて書いた行コメントは、1 つの文章。 */
function passages<C extends Comment>(comments: readonly C[]): { first: C; text: string }[] {
  const found: { first: C; text: string; end: number }[] = [];
  for (const own of comments) {
    const text = own.value.replaceAll(/\s*\n\s*\*?\s*/gu, "");
    const last = found.at(-1);
    if (last !== undefined && own.type === "Line" && own.loc.start.line === last.end + 1) {
      last.text += text.trim();
      last.end = own.loc.end.line;
    } else found.push({ first: own, text, end: own.loc.end.line });
  }
  return found;
}

/** `isThere` は、その名前のテストがあるか (名前だけか、リポジトリの根からの Rust のファイル)。 */
export const sameNeedsTest = (isThere: (test: string) => boolean) =>
  defineRule({
    meta: {
      type: "problem",
      schema: [],
      messages: {
        unnamed:
          "Rust と同じだと言うなら、それを確かめるテストの名前も書く (例: `(答え合わせ: src/test/clipPlaces.test.ts)`)。無ければ、crates/aoto-harness/tests/window_rules.rs に答えの表を足し、src/test/ のテストで比べる。",
        gone: "コメントの言うテスト {{name}} がない。名前が変わったなら直し、無くなったなら、同じだと確かめるものを足す。",
      },
    },
    create(context) {
      if (ASIDE.test(context.filename)) return {};
      return {
        Program() {
          for (const { first, text } of passages(context.sourceCode.getAllComments())) {
            if (!text.split("。").some((sentence) => RUST.test(sentence) && CLAIM.test(sentence))) continue;
            const named = text.match(TEST) ?? [];
            const gone = named.find((name) => !isThere(name));
            if (named.length === 0) context.report({ loc: first.loc, messageId: "unnamed" });
            else if (gone !== undefined) context.report({ loc: first.loc, messageId: "gone", data: { name: gone } });
          }
        },
      };
    },
  });
