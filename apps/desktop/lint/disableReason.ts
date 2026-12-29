// aoto/disable-needs-description: ルールを止めるコメントには、理由を書く (lint/aoto-plugin.ts が登録する)。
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
