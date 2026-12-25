// aoto/no-position-identity: 並びの中の位置で「どれか」を決めない (lint/aoto-plugin.ts が登録する)。
import { defineRule, type ESTree } from "@oxlint/plugins";

/** 並びを 1 つずつ回す関数。コールバックの 2 つめの引数が、並びの中の位置。 */
const ITERATORS = new Set(["map", "flatMap", "forEach", "filter", "find", "findLast", "some", "every"]);
const EQUALITY = new Set(["===", "!==", "==", "!="]);

type FunctionNode = ESTree.ArrowFunctionExpression | ESTree.Function;

const isFunction = (node: ESTree.Node): node is FunctionNode =>
  node.type === "ArrowFunctionExpression" || node.type === "FunctionExpression" || node.type === "FunctionDeclaration";

/** `xs.map((x, i) => ...)` のコールバックで、2 つめの引数 (位置) の名前が `name` か。 */
function isIterationOver(node: FunctionNode, name: string): boolean {
  const [, index] = node.params;
  if (index?.type !== "Identifier" || index.name !== name) return false;
  const call = node.parent;
  if (call.type !== "CallExpression" || call.arguments[0] !== node) return false;
  const { callee } = call;
  return (
    callee.type === "MemberExpression" &&
    !callee.computed &&
    callee.property.type === "Identifier" &&
    ITERATORS.has(callee.property.name)
  );
}

/** `node` は、関数 `owner` の引数の宣言そのものか (`(x, i) =>` の `i`。使っている場所ではない)。 */
const isParameterOf = (owner: FunctionNode, node: ESTree.Node): boolean => owner.params.some((param) => param === node);

/** `child` が `parent` の中で、位置を「どれか」を決めるのに使う場所にあれば、その使い方。 */
function identifyingUse(child: ESTree.Node, parent: ESTree.Node): string | undefined {
  if (parent.type === "BinaryExpression" && EQUALITY.has(parent.operator)) return "比較";
  if (parent.type === "JSXAttribute" && parent.name.type === "JSXIdentifier" && parent.name.name === "key") {
    return "key";
  }
  if (parent.type === "MemberExpression" && parent.computed && parent.property === child) return "添字";
  if (parent.type === "CallExpression" && parent.callee !== child) return "関数の引数";
  return undefined;
}

/**
 * `xs.map((x, i) => ...)` の `i` を、key・比較・添字・関数の引数に使っていたら報告する。
 * 表示する番号 (`{i + 1}`、`number={i + 1}`、`シーン${i + 1}`) には使ってよい。
 */
export const noPositionIdentity = defineRule({
  meta: {
    type: "problem",
    schema: [],
    messages: {
      position:
        '並びの中の位置 ({{name}}) を {{use}} に使わない。位置は、CLI や Undo で並びが変わると別のものを指す。「どれか」は ID で決める: key と比較には track.id / scene.id / clip.id / note.id を使い、Command には src/logic/ の関数にトラックやノートそのものを渡して ID で指させる (例: stepGain(track, 1)、begin("move", note.id))。並びどうしを突き合わせる計算は src/logic/ に書く (例: src/logic/slots.ts の slotsOf)。位置を使ってよいのは、表示する番号 ({{name}} + 1) だけ。',
    },
  },
  create(context) {
    return {
      Identifier(node) {
        let use: string | undefined;
        let crossedFunction = false;
        let child: ESTree.Node = node;
        for (let parent: ESTree.Node | null = node.parent; parent; child = parent, parent = parent.parent) {
          if (isFunction(parent)) {
            if (isParameterOf(parent, child)) return;
            if (isIterationOver(parent, node.name)) {
              if (use !== undefined) context.report({ node, messageId: "position", data: { name: node.name, use } });
              return;
            }
            // 中の関数が引数になっているだけなら、位置そのものを渡してはいない。
            crossedFunction = true;
          } else if (!crossedFunction) {
            use ??= identifyingUse(child, parent);
          }
        }
      },
    };
  },
});
