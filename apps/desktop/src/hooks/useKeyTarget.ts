import { useEffect, useEffectEvent, useId } from "react";
import { createKeyTargets, keyTarget, type LocalHandlers, type TargetRole } from "../logic/keyFocus";

/**
 * 部品が宣言した操作の置き場。窓にキーのリスナーは 1 つ (src/hooks/useKeyboard.ts) なので、置き場も 1 つ。
 */
export const KEY_TARGETS = createKeyTargets();

/**
 * この部品が引き受ける操作 (やめる = Escape、確定する = Enter、書き換えを始める = Enter / F2) を宣言する。
 * どのキーかは、部品は知らない (src/logic/keymap.ts が決める)。部品は、キーのリスナーを持たない。
 *
 * 戻り値の属性を、引き受ける要素に付ける: フォーカスがその中にあるとき、その操作がここへ来る。
 * 「やめる」は、フォーカスがどこにあっても来る: 途中のドラッグ (`role: "drag"`) がいちばん先で、フォーカスを囲む部品、
 * いちばん新しく宣言した部品 (開いている欄) と続く。ダイアログが出ているあいだは、ダイアログ自身 (`role: "dialog"`) と、
 * その中の部品の宣言にだけ来る。
 * `active` が false のあいだは、宣言しない。
 */
export function useKeyTarget(
  handlers: LocalHandlers,
  { active = true, role = "part" }: { active?: boolean; role?: TargetRole } = {},
): ReturnType<typeof keyTarget> {
  const id = useId();
  const current = useEffectEvent(() => handlers);
  useEffect(() => (active ? KEY_TARGETS.declare(id, current, role) : undefined), [id, active, role]);
  return keyTarget(id);
}
