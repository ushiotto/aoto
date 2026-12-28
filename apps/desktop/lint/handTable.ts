// aoto/no-hand-table: Rust の型を引く数の表を、手で書かない (lint/aoto-plugin.ts が登録する)。
// Rust の側の数が変わっても、どの検査も落ちないまま、画面だけが古い数で計算し続ける。
import { defineRule, type ESTree } from "@oxlint/plugins";

const ARITHMETIC = new Set(["+", "-", "*", "/", "%", "**"]);

/** 書いてある数か、数だけの式 (`1 / 3`、`-70`) か。 */
function isNumber(node: ESTree.Node): boolean {
  if (node.type === "Literal") return typeof node.value === "number";
  if (node.type === "UnaryExpression") return isNumber(node.argument);
  return (
    node.type === "BinaryExpression" && ARITHMETIC.has(node.operator) && isNumber(node.left) && isNumber(node.right)
  );
}

/** 式の中に、書いてある数があるか。関数の中は見ない (数ではなく、手順)。 */
function holdsNumber(node: ESTree.Node): boolean {
  if (node.type === "ObjectExpression")
    return node.properties.some((property) => property.type === "Property" && holdsNumber(property.value));
  if (node.type === "ArrayExpression") return node.elements.some((element) => element !== null && holdsNumber(element));
  if (node.type === "TSAsExpression" || node.type === "TSSatisfiesExpression") return holdsNumber(node.expression);
  return isNumber(node);
}

/** 型が `Record<K, ...>` か `{ [k in K]: ... }` なら、その `K`。`Readonly` や `Partial` の中も見る。 */
function keyOf(type: ESTree.Node): ESTree.Node | undefined {
  if (type.type === "TSMappedType") return type.constraint;
  if (type.type !== "TSTypeReference") return undefined;
  const [first] = type.typeArguments?.params ?? [];
  if (first === undefined || type.typeName.type !== "Identifier") return undefined;
  if (type.typeName.name === "Record") return first;
  return type.typeName.name === "Readonly" || type.typeName.name === "Partial" ? keyOf(first) : undefined;
}

/** `generated` は、Rust から生成された型の名前。 */
export const noHandTable = (generated: ReadonlySet<string>) =>
  defineRule({
    meta: {
      type: "problem",
      schema: [],
      messages: {
        table:
          "{{name}} は Rust から生成された型。それを引く数の表を手で書かない (Rust の側が変わっても、何も落ちない)。crates/aoto-harness/tests/engine_tables.rs に表を足し、scripts/gen-types.sh で src/bindings/ に書き出して、src/parameters.ts から読む (例: SCALES)。Rust に無い、画面だけの数なら、`// oxlint-disable-next-line aoto/no-hand-table -- 理由` と、Rust に無いことを書く。",
      },
    },
    create(context) {
      const check = (type: ESTree.Node, value: ESTree.Node) => {
        const key = keyOf(type);
        if (key === undefined || !holdsNumber(value)) return;
        const name = context.sourceCode
          .getText(key)
          .match(/\w+/gu)
          ?.find((word) => generated.has(word));
        if (name !== undefined) context.report({ node: type, messageId: "table", data: { name } });
      };
      return {
        VariableDeclarator(node) {
          if (node.id.type === "Identifier" && node.id.typeAnnotation && node.init)
            check(node.id.typeAnnotation.typeAnnotation, node.init);
        },
        TSSatisfiesExpression(node) {
          check(node.typeAnnotation, node.expression);
        },
      };
    },
  });
