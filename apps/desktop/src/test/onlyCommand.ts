// テスト用: 操作が送る、ただ 1 つの Command。
import { commandsOf, type Action, type ScreenCommand } from "../logic/action";
import type { Project } from "../types";

/** `project` に対して `action` が送る Command。何も送らなければ null、2 つ以上なら間違い。 */
export function commandOf(action: Action, project: Project): ScreenCommand | null {
  const [only, ...others] = commandsOf(action, project);
  if (others.length > 0) throw new Error("the action sends more than one command");
  return only ?? null;
}
