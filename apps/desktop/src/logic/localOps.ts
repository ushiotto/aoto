// 部品が引き受ける、画面だけの操作 (src/hooks/useKeyTarget.ts で宣言する) を、キーの表の行から指す。
import type { Context, UiOp } from "./keyPress";
import type { LocalOp } from "./localOp";

/** フォーカスのある部品が引き受ける操作。`ops` のうち、引き受けるものの 1 つめ。 */
export const local =
  (...ops: readonly LocalOp[]) =>
  ({ focus }: Pick<Context, "focus">): UiOp | null => {
    const op = ops.find((candidate) => focus.local.includes(candidate));
    return op === undefined ? null : { type: "local", op };
  };
