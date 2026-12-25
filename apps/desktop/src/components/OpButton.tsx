import type { ComponentProps } from "react";
import type { OperationId } from "../logic/keymap";

interface Props extends ComponentProps<"button"> {
  /** この画面の操作 (キーの登録簿 src/logic/keymap.ts の id)。登録していない名前は、型が通らない。 */
  operation: OperationId;
}

/**
 * 画面のボタン。直に `<button>` は描かず、どれもこれを使う (lint の aoto/button-needs-operation)。どの操作のボタンかを
 * `data-operation` に出し、押したときに送るものが、登録簿に書いてあるとおりかを、src/test/operations.test.tsx が確かめる。
 */
export function OpButton({ operation, ...rest }: Props) {
  return <button {...rest} data-operation={operation} />;
}
