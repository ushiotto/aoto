// aoto/no-raw-input: 文字を打つ欄を描く場所を、src/components/TextFields.tsx だけにする (lint/aoto-plugin.ts が登録する)。
// 打ちかけには、持ち主が替わる・消える・答えが届くといった終わり方があり、欄ごとに書くと、別のものに確定するか、打っていた文字と
// フォーカスを失う。
import { defineRule } from "@oxlint/plugins";

const TYPED = new Set(["input", "textarea"]);

export const noRawInput = defineRule({
  meta: {
    type: "problem",
    schema: [],
    messages: {
      raw: "<{{tag}}> をここで直に描かない。src/components/TextFields.tsx の欄を使う: 値や名前の場所に書き換えるあいだだけ出すなら EditInput (何を書き換えているかは src/hooks/useBound.ts で持ち、替わったら欄を消す)、いつも出ている範囲の両端なら RangeInputs、値 1 つなら ValueInput、一覧を絞るだけなら SearchInput。打ちかけを捨てるとき・送るときは、その欄が受け持つ。",
      editable:
        "contentEditable で文字を打たせない。src/components/TextFields.tsx の欄 (EditInput / RangeInputs / SearchInput) を使う。",
    },
  },
  create(context) {
    return {
      JSXOpeningElement(node) {
        if (node.name.type === "JSXIdentifier" && TYPED.has(node.name.name))
          context.report({ node, messageId: "raw", data: { tag: node.name.name } });
      },
      JSXAttribute(node) {
        if (node.name.type === "JSXIdentifier" && node.name.name === "contentEditable")
          context.report({ node, messageId: "editable" });
      },
    };
  },
});
