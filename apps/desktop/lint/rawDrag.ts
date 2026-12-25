// aoto/no-raw-drag: ポインターの動きを聞く場所を、src/hooks/usePointerHold.ts だけにする (lint/aoto-plugin.ts が登録する)。
// ドラッグには離す以外の終わり方があり、書き忘れると、戻ってきたあともドラッグが続く。
import { defineRule, type ESTree } from "@oxlint/plugins";
import { nameOf, namesOf, textsOf } from "./operations.ts";

/** 押したあとのポインターの出来事 (`pointermove`、`mouseup`、`touchend`、`lostpointercapture` など)。 */
const DRAG_EVENT =
  /^(?:pointer(?:move|rawupdate|up|cancel)|(?:got|lost)pointercapture|mouse(?:move|up)|touch(?:start|move|end|cancel))$/u;
/** それを聞く属性 (React の `onPointerMove` と `onPointerMoveCapture`、DOM の `onpointermove`)。 */
const isDragHandler = (name: string) => {
  const event = /^on(?<event>\w+)$/u.exec(name)?.groups?.["event"]?.toLowerCase() ?? "";
  return DRAG_EVENT.test(event) || DRAG_EVENT.test(event.replace(/capture$/u, ""));
};
const CAPTURES = new Set(["setPointerCapture", "releasePointerCapture"]);
const isCapture = (name: string) => CAPTURES.has(name);

export const noRawDrag = defineRule({
  meta: {
    type: "problem",
    schema: [],
    messages: {
      raw: "ポインターの動きを、ここで直に扱わない ({{name}})。ドラッグは src/hooks/usePointerHold.ts を通す: usePointerHold(dragging, { move, drop, lost, cancel }) を呼び、`onPointerDown` で take(e)、返ってきた handlers を要素に広げて渡す (例: src/hooks/useNoteDrag.ts)。窓がうしろに回ったとき・ポインターを失ったとき・Escape・ダイアログで終わることは、そのフックが受け持つ。",
    },
  },
  create(context) {
    const check = (node: ESTree.Node, names: readonly string[], matches: (name: string) => boolean) => {
      const found = names.filter((name) => matches(name));
      if (found.length > 0) context.report({ node, messageId: "raw", data: { name: found.join(" / ") } });
    };
    return {
      JSXAttribute(node) {
        if (node.name.type === "JSXIdentifier") check(node, [node.name.name], isDragHandler);
      },
      Property(node) {
        const names = namesOf(context, node.key, node.computed);
        check(node, names, isDragHandler);
        // `const { setPointerCapture } = element`
        if (node.parent.type === "ObjectPattern") check(node, names, isCapture);
      },
      AssignmentExpression(node) {
        if (node.left.type === "MemberExpression")
          check(node, namesOf(context, node.left.property, node.left.computed), isDragHandler);
      },
      MemberExpression(node) {
        check(node, namesOf(context, node.property, node.computed), isCapture);
      },
      CallExpression(node) {
        const { callee } = node;
        const called =
          callee.type === "MemberExpression"
            ? nameOf(context, callee.property, callee.computed)
            : nameOf(context, callee, false);
        const [event] = node.arguments;
        if (called !== "addEventListener" || event === undefined) return;
        // 名前が決まらない addEventListener は、aoto/no-key-listener が止める。
        check(node, textsOf(context, event) ?? [], (text) => DRAG_EVENT.test(text));
      },
    };
  },
});
