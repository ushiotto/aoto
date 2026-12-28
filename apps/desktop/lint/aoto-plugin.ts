// aoto のフロントエンドの決まりを検査する oxlint のルール。
// どのルールも、違反したときに「どこへ何を書けばよいか」をメッセージで伝える。
import { readdirSync, readFileSync } from "node:fs";
import { basename, join } from "node:path";
import { definePlugin, defineRule, type ESTree } from "@oxlint/plugins";
import { noHandTable } from "./handTable.ts";
import { buttonNeedsOperation, noKeyListener } from "./operations.ts";
import { noPositionIdentity } from "./positionIdentity.ts";
import { noRawDrag } from "./rawDrag.ts";
import { noRawInput } from "./rawInput.ts";

const bindingsDir = join(import.meta.dirname, "../src/bindings");

/** Rust から生成された型の名前 (Command, Project, ...)。 */
const bindingTypes = new Set(
  readdirSync(bindingsDir)
    .filter((file) => file.endsWith(".ts") && file !== "index.ts")
    .map((file) => basename(file, ".ts")),
);

/** `Command` の variant 名 (track_add, ...)。 */
const commandVariants = new Set(
  Array.from(readFileSync(join(bindingsDir, "Command.ts"), "utf8").matchAll(/"type": "(\w+)"/gu), (m) => m[1]),
);

const EFFECT_HOOKS = new Set(["useEffect", "useLayoutEffect", "useInsertionEffect"]);
const COLOR_STYLE = /colou?r|background|border|outline|fill|stroke|shadow|radius/iu;
const COLOR_LITERAL =
  /#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})(?![0-9a-z])|\b(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch|color-mix)\(/iu;
const NUMBER_FORMATTERS = new Set(["toFixed", "toPrecision", "toLocaleString", "padStart", "padEnd"]);
const DISABLE_DIRECTIVE = /^\s*(?:eslint|oxlint)-disable(?:-next-line|-line)?\b/u;
const DIRECTIVE_REASON = /\s--\s+\S/u;

/** `foo.bar` や `{ bar: ... }` の `bar`。計算されたキーは undefined。 */
function staticName(node: ESTree.Node, computed: boolean): string | undefined {
  if (computed) return undefined;
  if (node.type === "Identifier") return node.name;
  if (node.type === "Literal" && typeof node.value === "string") return node.value;
  return undefined;
}

export default definePlugin({
  meta: { name: "aoto" },
  rules: {
    "no-raw-effect": defineRule({
      meta: {
        type: "problem",
        schema: [],
        messages: {
          raw: "{{name}} は src/hooks/ の中だけで使う。ここでは、目的を名前にしたフックを src/hooks/ から呼ぶ (例: useViewSync, useKeyTarget)。合うものが無ければ src/hooks/ に 1 つ足す。値を計算するだけなら effect は要らない — レンダー中に計算する。",
        },
      },
      create(context) {
        return {
          ImportDeclaration(node) {
            if (node.source.value !== "react") return;
            for (const specifier of node.specifiers) {
              if (specifier.type !== "ImportSpecifier") continue;
              const name = staticName(specifier.imported, false);
              if (name !== undefined && EFFECT_HOOKS.has(name)) {
                context.report({ node: specifier, messageId: "raw", data: { name } });
              }
            }
          },
          MemberExpression(node) {
            const name = staticName(node.property, node.computed);
            if (name !== undefined && EFFECT_HOOKS.has(name)) {
              context.report({ node, messageId: "raw", data: { name } });
            }
          },
        };
      },
    }),

    "no-handwritten-binding-type": defineRule({
      meta: {
        type: "problem",
        schema: [],
        messages: {
          duplicate:
            "型 {{name}} は Rust から生成されている (src/bindings/{{name}}.ts)。同じ名前の型を手で書かずに src/types.ts から import する。形を変えたいときは Rust の型 (crates/aoto-core、crates/aoto-ipc) を変えて scripts/gen-types.sh を実行する。一部だけ使うなら Pick<{{name}}, ...> や Exclude<{{name}}, ...> にして別の名前を付ける。",
        },
      },
      create(context) {
        const check = (id: ESTree.BindingIdentifier) => {
          if (bindingTypes.has(id.name)) context.report({ node: id, messageId: "duplicate", data: { name: id.name } });
        };
        return {
          TSTypeAliasDeclaration(node) {
            check(node.id);
          },
          TSInterfaceDeclaration(node) {
            check(node.id);
          },
          TSEnumDeclaration(node) {
            check(node.id);
          },
          ClassDeclaration(node) {
            if (node.id) check(node.id);
          },
        };
      },
    }),

    "no-color-outside-css": defineRule({
      meta: {
        type: "problem",
        schema: [],
        messages: {
          style:
            "inline style で {{name}} を決めない。色・線・角は src/styles.css のクラスに書き、色は :root の CSS 変数 (var(--accent) など) を使う。状態で見た目を変えるなら className を切り替える。",
          literal:
            "色を直接書かない ({{value}})。色は src/styles.css の :root にある CSS 変数だけで決める。新しい色が要るなら :root に変数を足して CSS から var(--名前) で使う。",
        },
      },
      create(context) {
        const checkText = (node: ESTree.Node, text: string) => {
          const found = COLOR_LITERAL.exec(text);
          if (found) context.report({ node, messageId: "literal", data: { value: found[0] } });
        };
        return {
          JSXAttribute(node) {
            if (node.name.type !== "JSXIdentifier" || node.name.name !== "style") return;
            if (node.value?.type !== "JSXExpressionContainer" || node.value.expression.type !== "ObjectExpression")
              return;
            for (const property of node.value.expression.properties) {
              if (property.type !== "Property") continue;
              const name = staticName(property.key, property.computed);
              if (name !== undefined && COLOR_STYLE.test(name)) {
                context.report({ node: property.key, messageId: "style", data: { name } });
              }
            }
          },
          Literal(node) {
            if (typeof node.value === "string") checkText(node, node.value);
          },
          TemplateElement(node) {
            checkText(node, node.value.raw);
          },
        };
      },
    }),

    "disable-needs-description": defineRule({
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
    }),

    "no-position-identity": noPositionIdentity,
    "no-key-listener": noKeyListener,
    "no-hand-table": noHandTable(bindingTypes),
    "no-raw-drag": noRawDrag,
    "no-raw-input": noRawInput,
    "button-needs-operation": buttonNeedsOperation,

    "no-command-literal-in-component": defineRule({
      meta: {
        type: "problem",
        schema: [],
        messages: {
          literal:
            'Command ({ type: "{{variant}}" }) をコンポーネントの中で組み立てない。src/logic/ の .ts に Command を返す関数を書き (例: src/logic/trackCommands.ts)、単体テストを足して、ここでは run(その関数(...)) と呼ぶ。',
        },
      },
      create(context) {
        return {
          Property(node) {
            if (staticName(node.key, node.computed) !== "type") return;
            const variant = node.value.type === "Literal" ? node.value.value : undefined;
            if (typeof variant === "string" && commandVariants.has(variant)) {
              context.report({ node, messageId: "literal", data: { variant } });
            }
          },
        };
      },
    }),

    "no-formatting-in-component": defineRule({
      meta: {
        type: "problem",
        schema: [],
        messages: {
          format:
            "数値の整形 (.{{name}}) をコンポーネントの中でしない。src/logic/ の .ts に整形の関数を書き (例: formatDb, formatHz)、単体テストを足して、ここではそれを呼ぶ。",
        },
      },
      create(context) {
        return {
          CallExpression(node) {
            if (node.callee.type !== "MemberExpression") return;
            const name = staticName(node.callee.property, node.callee.computed);
            if (name !== undefined && NUMBER_FORMATTERS.has(name)) {
              context.report({ node: node.callee.property, messageId: "format", data: { name } });
            }
          },
        };
      },
    }),
  },
});
