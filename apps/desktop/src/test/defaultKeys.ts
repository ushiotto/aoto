// 既定のキーで押したときの操作。画面は、人が選んだキーの付いた表で当てる (src/hooks/useKeys.ts)。
import { OPERATIONS } from "../logic/keymap";
import { resolveIn, type Focus, type KeyState, type Press, type Resolved } from "../logic/keyPress";

export const resolve = (press: Press, focus: Focus, state: KeyState): Resolved | null =>
  resolveIn(OPERATIONS, press, focus, state);
