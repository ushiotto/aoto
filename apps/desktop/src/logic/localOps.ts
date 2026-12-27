// 部品が引き受ける、画面だけの操作 (src/hooks/useKeyTarget.ts で宣言する) を、キーの表の行から指す。
import type { Context, LocalOp, UiOp } from "./keyPress";

const LOCAL: Readonly<Record<LocalOp, true>> = {
  cancel: true,
  commit: true,
  edit: true,
  next: true,
  previous: true,
  extend_next: true,
  extend_previous: true,
  select_all: true,
  zoom_in: true,
  zoom_out: true,
  zoom_whole: true,
};
const isLocalOp = (name: string): name is LocalOp => Object.hasOwn(LOCAL, name);
export const LOCAL_OPS: readonly LocalOp[] = Object.keys(LOCAL).filter((name) => isLocalOp(name));

/** フォーカスのある部品が引き受ける操作。`ops` のうち、引き受けるものの 1 つめ。 */
export const local =
  (...ops: readonly LocalOp[]) =>
  ({ focus }: Pick<Context, "focus">): UiOp | null => {
    const op = ops.find((candidate) => focus.local.includes(candidate));
    return op === undefined ? null : { type: "local", op };
  };
