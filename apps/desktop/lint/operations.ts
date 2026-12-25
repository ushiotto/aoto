// aoto/no-key-listener と aoto/button-needs-operation: 画面の操作は、キーもボタンも、登録簿 (src/logic/keymap.ts) を通す
// (lint/aoto-plugin.ts が登録する)。名前を文字列として探すのではなく、定数・連結・条件式をたどって、値で判断する。
import { defineRule, type Context, type ESTree, type Scope } from "@oxlint/plugins";

/** たどるのをやめる深さ (`const a = a` のような輪で止まらないように)。 */
const MAX_DEPTH = 10;

/** `const name = <式>` の式。書き換えられる変数・引数・import なら null。 */
function constantOf(context: Context, node: ESTree.Node, name: string): ESTree.Node | null {
  let scope: Scope | null = context.sourceCode.getScope(node);
  while (scope !== null && !scope.set.has(name)) scope = scope.upper;
  const [definition, ...others] = scope?.set.get(name)?.defs ?? [];
  if (definition === undefined || others.length > 0) return null;
  const declarator = definition.node;
  if (declarator.type !== "VariableDeclarator" || declarator.id.type !== "Identifier") return null;
  if (declarator.parent.type !== "VariableDeclaration" || declarator.parent.kind !== "const") return null;
  return declarator.init;
}

type Texts = readonly string[] | null;

/** 2 つの式の値を、つなげたもの。 */
const joined = (left: Texts, right: Texts): Texts =>
  left === null || right === null ? null : left.flatMap((a) => right.map((b) => a + b));

const either = (left: Texts, right: Texts): Texts => (left === null || right === null ? null : [...left, ...right]);

/** 型の注釈・括弧・JSX の `{ }` を外した、中の式。 */
function bare(node: ESTree.Node): ESTree.Node {
  let inner = node;
  while (
    inner.type === "TSAsExpression" ||
    inner.type === "TSSatisfiesExpression" ||
    inner.type === "TSNonNullExpression" ||
    inner.type === "ParenthesizedExpression" ||
    inner.type === "JSXExpressionContainer"
  ) {
    inner = inner.expression;
  }
  return inner;
}

/** 式がとりうる文字列のすべて。このファイルを読むだけでは決まらなければ null。 */
export function textsOf(context: Context, wrapped: ESTree.Node, depth = 0): Texts {
  if (depth > MAX_DEPTH) return null;
  const node = bare(wrapped);
  const next = (child: ESTree.Node | null) => (child === null ? null : textsOf(context, child, depth + 1));
  if (node.type === "Literal") return typeof node.value === "string" ? [node.value] : null;
  if (node.type === "Identifier") return next(constantOf(context, node, node.name));
  if (node.type === "MemberExpression") return next(memberOf(context, node, depth));
  if (node.type === "ConditionalExpression") return either(next(node.consequent), next(node.alternate));
  if (node.type === "BinaryExpression" && node.operator === "+") return joined(next(node.left), next(node.right));
  if (node.type !== "TemplateLiteral") return null;
  let all: Texts = [""];
  for (const [at, quasi] of node.quasis.entries()) {
    all = joined(all, [quasi.value.cooked ?? quasi.value.raw]);
    const expression = node.expressions[at];
    if (expression !== undefined) all = joined(all, next(expression));
  }
  return all;
}

/** `NAMES.down` の `down` の値。`const NAMES = { down: "keydown" }` がこのファイルにあるときだけ。 */
function memberOf(context: Context, node: ESTree.MemberExpression, depth: number): ESTree.Node | null {
  if (node.object.type !== "Identifier") return null;
  const value = constantOf(context, node, node.object.name);
  const owner = value === null ? null : bare(value);
  if (owner?.type !== "ObjectExpression") return null;
  const name = nameOf(context, node.property, node.computed, depth);
  const found = owner.properties.find(
    (property) => property.type === "Property" && nameOf(context, property.key, property.computed, depth) === name,
  );
  return found?.type === "Property" ? found.value : null;
}

/** `foo.bar` / `foo["bar"]` / `{ bar: ... }` の `bar` がとりうる名前のすべて (条件式なら両方)。決まらなければ空。 */
export const namesOf = (context: Context, node: ESTree.Node, computed: boolean): readonly string[] =>
  !computed && node.type === "Identifier" ? [node.name] : (textsOf(context, node) ?? []);

/** {@link namesOf} が 1 つに決まるときの、その名前。決まらなければ undefined。 */
export function nameOf(context: Context, node: ESTree.Node, computed: boolean, depth = 0): string | undefined {
  if (!computed && node.type === "Identifier") return node.name;
  const texts = textsOf(context, node, depth + 1);
  return texts?.length === 1 ? texts[0] : undefined;
}

const KEY_EVENT = /^key(?:down|up|press)$/u;
/** `onKeyDown` (React の属性) と `onkeydown` (DOM のプロパティ)。 */
const KEY_HANDLER = /^on(?:key|Key)(?:down|Down|up|Up|press|Press)(?:Capture)?$/u;
const ADD = "addEventListener";

const HOW =
  "キーを足すなら src/logic/keymap.ts の表に行を足す。部品が Escape / Enter / F2 を受けたいなら src/hooks/useKeyTarget.ts で操作 (cancel / commit / edit) を宣言する。場所で効き方を変えたいなら、要素に `{...keyArea(...)}` を付ける (src/logic/keyFocus.ts)。";

/** オプション `{ max }` (そのファイルにあってよいリスナーの数)。無ければ 0。 */
function maxOf(options: readonly unknown[]): number {
  const [option] = options;
  if (typeof option !== "object" || option === null || !("max" in option)) return 0;
  return typeof option.max === "number" ? option.max : 0;
}

export const noKeyListener = defineRule({
  meta: {
    type: "problem",
    schema: [{ type: "object", properties: { max: { type: "integer", minimum: 0 } }, additionalProperties: false }],
    messages: {
      listener: `キーのリスナーは src/hooks/useKeyboard.ts の 1 つだけ (入力欄の中・変換中・ダイアログの下で効かない決まりを、通らなくなる)。${HOW}`,
      unresolved: `addEventListener の出来事の名前が、このファイルでは決まらない (キーの出来事かもしれない)。名前を文字列で直に書く。${HOW}`,
      alias: `addEventListener を別の名前や call / apply で呼ばない (何を聞いているかが見えなくなる)。window.addEventListener("名前", ...) と直に呼ぶ。${HOW}`,
    },
  },
  create(context) {
    let left = maxOf(context.options);
    const report = (node: ESTree.Node) => {
      left -= 1;
      if (left < 0) context.report({ node, messageId: "listener" });
    };
    const isAdd = (node: ESTree.Node) =>
      node.type === "Identifier"
        ? node.name === ADD
        : node.type === "MemberExpression" && nameOf(context, node.property, node.computed) === ADD;
    return {
      CallExpression(node) {
        if (!isAdd(node.callee)) return;
        const [event] = node.arguments;
        const names = event === undefined ? null : textsOf(context, event);
        if (names === null) context.report({ node, messageId: "unresolved" });
        else if (names.some((name) => KEY_EVENT.test(name))) report(node);
      },
      MemberExpression(node) {
        const called = node.parent.type === "CallExpression" && node.parent.callee === node;
        if (!called && isAdd(node)) context.report({ node, messageId: "alias" });
      },
      Property(node) {
        const name = nameOf(context, node.key, node.computed);
        if (name === undefined) return;
        if (node.parent.type === "ObjectPattern" && name === ADD) context.report({ node, messageId: "alias" });
        if (KEY_HANDLER.test(name)) report(node);
      },
      JSXAttribute(node) {
        if (node.name.type === "JSXIdentifier" && KEY_HANDLER.test(node.name.name)) report(node);
      },
      AssignmentExpression(node) {
        if (node.left.type !== "MemberExpression") return;
        const name = nameOf(context, node.left.property, node.left.computed);
        if (name !== undefined && KEY_HANDLER.test(name)) report(node);
      },
    };
  },
});

/** 押すための `input`。 */
const PRESSED_INPUTS = new Set(["button", "submit", "reset", "image"]);

export const buttonNeedsOperation = defineRule({
  meta: {
    type: "problem",
    schema: [],
    messages: {
      raw: 'ボタンを直に描かない。src/components/OpButton.tsx を使い、`operation` に登録簿 (src/logic/keymap.ts) の操作の id を書く (例: <OpButton operation="undo" ...>)。合う操作が無ければ、登録簿に行を足す: 送る Command か依頼と、キーボードでの行き方を書く。画面だけの操作なら、CLI に無い理由を書く。',
    },
  },
  create(context) {
    const isButton = (node: ESTree.Node) => textsOf(context, node)?.includes("button") === true;
    return {
      JSXOpeningElement(node) {
        if (node.name.type !== "JSXIdentifier") return;
        // `const Tag = "button"` と書いて、`<Tag>` と描いたもの。
        const { name } = node.name;
        const value = /^[a-z]/u.test(name) ? null : constantOf(context, node, name);
        if (name === "button" || (value !== null && isButton(value))) {
          context.report({ node, messageId: "raw" });
        }
      },
      JSXAttribute(node) {
        if (node.name.type !== "JSXIdentifier" || node.value === null) return;
        const values = textsOf(context, node.value) ?? [];
        const element = node.parent.type === "JSXOpeningElement" ? node.parent.name : null;
        const onInput = element?.type === "JSXIdentifier" && element.name === "input";
        if (
          (node.name.name === "role" && values.includes("button")) ||
          (node.name.name === "type" && onInput && values.some((value) => PRESSED_INPUTS.has(value)))
        ) {
          context.report({ node, messageId: "raw" });
        }
      },
      CallExpression(node) {
        const { callee } = node;
        const name =
          callee.type === "MemberExpression"
            ? nameOf(context, callee.property, callee.computed)
            : nameOf(context, callee, false);
        const [type] = node.arguments;
        if (name === "createElement" && type !== undefined && isButton(type)) {
          context.report({ node, messageId: "raw" });
        }
      },
    };
  },
});
