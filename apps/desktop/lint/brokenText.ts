// aoto/no-broken-text: 日本語の文を、JSX の行の折り返しで切らない (lint/aoto-plugin.ts が登録する)。
// JSX は、文の途中の折り返しを空白 1 つにする。英語なら語の間だが、日本語では、文の中に隙間が見える。
// タグや {} の隣の折り返しは、JSX が消すので、数えない。
import { defineRule } from "@oxlint/plugins";

const JAPANESE = /[\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Han}\u3000-\u303F\u30FB\u30FC\uFF00-\uFFEF]/u;
/** 文の途中の折り返しと、その両側の 1 字。右の字は、次の折り返しの左にもなるので、読み進めない。 */
const BREAK = /(\S)[^\S\n]*\n\s*(?=(\S))/gu;

export const noBrokenText = defineRule({
  meta: {
    type: "problem",
    schema: [],
    messages: {
      broken:
        "「{{left}}」と「{{right}}」の間の折り返しは、画面では空白になる。文を 1 つの文字列の定数にして (長ければ + でつなぐ)、{定数} と書く (例: src/components/SongView.tsx の EMPTY)。",
    },
  },
  create(context) {
    return {
      JSXText(node) {
        for (const [, left = "", right = ""] of node.value.matchAll(BREAK)) {
          if (JAPANESE.test(left) || JAPANESE.test(right))
            context.report({ node, messageId: "broken", data: { left, right } });
        }
      },
    };
  },
});
